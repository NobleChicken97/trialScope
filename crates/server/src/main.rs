//! Binary entry point: loads the index, document store and parsed rules,
//! then serves the HTTP API on `0.0.0.0:8080`.
//!
//! Arguments (all optional, environment variables in brackets):
//! `--index DIR` (`BROWS_PRIV_INDEX_DIR`), `--pointer FILE`
//! (`BROWS_PRIV_INDEX_POINTER`, a file containing the version directory to
//! serve, resolved on startup and re-read by `POST /admin/reload`),
//! `--store DIR` (`BROWS_PRIV_STORE_DIR`), `--rules DIR`
//! (`BROWS_PRIV_RULES_DIR`), `--addr HOST:PORT` (`BROWS_PRIV_ADDR`) and
//! `--expand on|off` (`BROWS_PRIV_EXPAND`, default off: concept expansion on
//! the search endpoint). Rate limits come from
//! `BROWS_PRIV_RATE_LIMIT_RPS` / `BROWS_PRIV_RATE_LIMIT_BURST` (see
//! [`browspriv_server::rate_limit`]); `BROWS_PRIV_TRUSTED_PROXY` (default
//! off) keys the limiter buckets by the `CloudFront-Viewer-Address` viewer IP
//! instead of the direct peer address, for deployments reachable only through
//! `CloudFront`. BM25F field weights come from
//! `ranking.json` in the index directory and `BROWS_PRIV_FIELD_WEIGHTS`
//! (see [`browspriv_server::ranking`]). `BROWS_PRIV_ADMIN_TOKEN` enables the
//! `POST /admin/reload` hot-swap endpoint. `BROWS_PRIV_RECORD_MODE`
//! (`indexed`|`stream`) selects how document records are read back and
//! `BROWS_PRIV_RECORD_DIR` overrides where the temporary decompressed sidecar
//! lives (see [`browspriv_server::records`]).

use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use browspriv_server::routes;
use browspriv_server::state::{AppState, DEFAULT_INDEX_DIR, DEFAULT_RULES_DIR, DEFAULT_STORE_DIR};
use browspriv_server::swap::{self, ServerState};

/// Default listen address.
const DEFAULT_ADDR: &str = "0.0.0.0:8080";

/// Command-line configuration.
struct Config {
    /// Index root, used when no pointer is configured.
    index_dir: PathBuf,
    /// Pointer file naming the version directory to serve.
    pointer: Option<PathBuf>,
    /// Document store directory.
    store_dir: PathBuf,
    /// Parsed-rules directory.
    rules_dir: PathBuf,
    /// Listen address.
    addr: SocketAddr,
    /// Concept expansion on the search endpoint (`--expand on|off`).
    expand: Option<bool>,
}

/// Loads the state and serves until interrupted.
#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Parses the configuration, loads the state and serves the router.
async fn run() -> Result<(), String> {
    let mut config = parse_config()?;
    if let Some(pointer) = &config.pointer {
        config.index_dir = swap::resolve_pointer(pointer).map_err(|error| {
            format!(
                "cannot resolve index pointer {}: {error}",
                pointer.display()
            )
        })?;
    }
    if let Some(expand) = config.expand {
        browspriv_server::search::set_expand(expand);
    }
    println!(
        "concept expansion: {}",
        if browspriv_server::search::expand_enabled() {
            "on"
        } else {
            "off"
        }
    );
    let state = AppState::load(&config.index_dir, &config.store_dir, &config.rules_dir)
        .map_err(|error| format!("cannot load server state: {error}"))?;
    println!(
        "loaded {} documents, {} rule sets, {} segments, index version {}, snapshot {}",
        state.document_count(),
        state.rules.len(),
        state.segments.len(),
        state.index_version,
        state.snapshot_date
    );
    println!("BM25F field weights: {}", state.ranking);

    let listener = tokio::net::TcpListener::bind(config.addr)
        .await
        .map_err(|error| format!("cannot bind {}: {error}", config.addr))?;
    println!("listening on http://{}", config.addr);

    let router_config = routes::ServerConfig::from_env();
    println!(
        "rate limit: {:.1} req/s, burst {} (key: {})",
        router_config.limiter.rps(),
        router_config.limiter.burst(),
        if router_config.limiter.trusted_proxy() {
            "CloudFront-Viewer-Address (trusted proxy)"
        } else {
            "direct peer address"
        }
    );
    let admin_token = env::var(swap::ADMIN_TOKEN_ENV)
        .ok()
        .filter(|token| !token.is_empty());
    match &config.pointer {
        Some(pointer) => println!(
            "index pointer: {} -> {} (admin reload {})",
            pointer.display(),
            config.index_dir.display(),
            if admin_token.is_some() {
                "enabled on POST /admin/reload"
            } else {
                "disabled (BROWS_PRIV_ADMIN_TOKEN unset)"
            }
        ),
        None => println!(
            "index pointer: none (admin reload {})",
            if admin_token.is_some() {
                "configured but no pointer to reload from"
            } else {
                "disabled (BROWS_PRIV_ADMIN_TOKEN unset)"
            }
        ),
    }
    let shared = Arc::new(ServerState::new(
        Arc::new(state),
        config.pointer,
        admin_token,
    ));
    let router = routes::router_with_config(shared, router_config);
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .map_err(|error| format!("server error: {error}"))
}

/// Parses `--flag value` arguments, falling back to environment variables and
/// then to the repository defaults.
fn parse_config() -> Result<Config, String> {
    let mut index_dir = None;
    let mut pointer = None;
    let mut store_dir = None;
    let mut rules_dir = None;
    let mut addr = None;
    let mut expand = None;

    let mut arguments = env::args().skip(1);
    while let Some(flag) = arguments.next() {
        let value = arguments
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--index" => index_dir = Some(PathBuf::from(value)),
            "--pointer" => pointer = Some(PathBuf::from(value)),
            "--store" => store_dir = Some(PathBuf::from(value)),
            "--rules" => rules_dir = Some(PathBuf::from(value)),
            "--addr" => addr = Some(value),
            "--expand" => {
                expand = Some(match value.as_str() {
                    "on" | "1" | "true" => true,
                    "off" | "0" | "false" => false,
                    other => {
                        return Err(format!("invalid --expand value: {other} (expected on|off)"));
                    }
                });
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let index_dir = index_dir
        .or_else(|| env::var_os("BROWS_PRIV_INDEX_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_INDEX_DIR));
    let pointer = pointer.or_else(|| env::var_os(swap::INDEX_POINTER_ENV).map(PathBuf::from));
    let store_dir = store_dir
        .or_else(|| env::var_os("BROWS_PRIV_STORE_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_STORE_DIR));
    let rules_dir = rules_dir
        .or_else(|| env::var_os("BROWS_PRIV_RULES_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_RULES_DIR));
    let addr = addr
        .or_else(|| env::var("BROWS_PRIV_ADDR").ok())
        .unwrap_or_else(|| DEFAULT_ADDR.to_owned());
    let addr = addr
        .parse()
        .map_err(|error| format!("invalid address {addr}: {error}"))?;

    Ok(Config {
        index_dir,
        pointer,
        store_dir,
        rules_dir,
        addr,
        expand,
    })
}

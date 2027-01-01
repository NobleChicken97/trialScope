//! Keeps `docs/api/openapi.yaml` honest against the axum router.
//!
//! The router in `crates/server/src/routes.rs` is the source of truth: every
//! path+method it serves must be documented, and the spec must not invent
//! endpoints. The spec is read with a minimal std-only YAML subset scanner
//! (mappings and block scalars - enough for the `info`, `paths` and
//! `components/schemas` sections this test inspects), so the test needs no
//! extra dev-dependency.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

/// Path+method pairs registered by `router_with_config` in
/// `crates/server/src/routes.rs` (the `.route(...)` calls in the router body).
///
/// Keep this list in sync with that router; the test compares the spec against
/// it in both directions.
const ROUTER_ROUTES: &[(&str, &str)] = &[
    ("/healthz", "get"),
    ("/metrics", "get"),
    ("/api/v1/search", "get"),
    ("/api/v1/suggest", "get"),
    ("/api/v1/match", "post"),
    ("/api/v1/profile/extract", "post"),
    ("/api/v1/trial/{nct_id}", "get"),
    ("/api/v1/trial/{nct_id}/fhir", "get"),
    ("/api/v1/stats", "get"),
    ("/admin/reload", "post"),
];

/// Paths whose 200 JSON response carries the safety statement (every JSON
/// response does; see `SAFETY_STATEMENT` in `crates/server/src/lib.rs`).
const SAFETY_PATHS: &[&str] = &[
    "/api/v1/search",
    "/api/v1/suggest",
    "/api/v1/match",
    "/api/v1/profile/extract",
    "/api/v1/trial/{nct_id}",
    "/api/v1/stats",
    "/admin/reload",
];

/// Paths that answer plain text and therefore carry no safety field.
const TEXT_PATHS: &[&str] = &["/healthz", "/metrics"];

/// Paths that answer a FHIR `application/fhir+json` document. The body
/// carries the safety statement inside a `ResearchStudy` `note` annotation,
/// never as a top-level `safety` property (not an R4 element), so these
/// paths assert its absence from the documented schema like `TEXT_PATHS`.
const FHIR_PATHS: &[&str] = &["/api/v1/trial/{nct_id}/fhir"];

/// Path+method pairs that must document a security requirement: the two routes
/// guarded by `BROWS_PRIV_ADMIN_TOKEN`. `/metrics` answers 404 with no token
/// configured, but it is still documented as authenticated.
const AUTHENTICATED_ROUTES: &[(&str, &str)] = &[("/metrics", "get"), ("/admin/reload", "post")];

/// `info.title` of the spec.
const EXPECTED_TITLE: &str = "TrialScope API";

/// Properties the server sends for shapes the spec must keep documenting.
///
/// This is the spec-side half of the guard: the router comparison above
/// catches missing endpoints, these entries catch a documented shape drifting
/// from the response structs in `routes.rs` / `matching.rs` / `metrics.rs`.
const REQUIRED_PROPERTIES: &[(&str, &[&str])] = &[
    ("TrialRecord", &["eligible_criteria", "safety"]),
    (
        "ResearchStudyFhir",
        &[
            "resourceType",
            "id",
            "meta",
            "identifier",
            "title",
            "status",
            "description",
            "phase",
            "category",
            "condition",
            "keyword",
            "location",
            "period",
            "relatedArtifact",
            "arm",
            "note",
        ],
    ),
    (
        "EligibleCriterion",
        &["id", "polarity", "kind", "confidence", "text", "span"],
    ),
    ("CriterionExplanation", &["line", "text", "kind"]),
    ("MatchGroupEntry", &["explanation", "safety"]),
    (
        "SearchResponse",
        &["results", "took_ms", "safety", "did_you_mean"],
    ),
    ("SearchResult", &["distance_km"]),
    ("SuggestResponse", &["suggestions", "took_ms", "safety"]),
    ("Suggestion", &["term", "source", "doc_freq"]),
    (
        "StatsResponse",
        &["latency", "safety", "query_shapes", "events"],
    ),
    (
        "Latency",
        &["p50_ms", "p95_ms", "p99_ms", "count", "buckets"],
    ),
    ("QueryShapes", &["total", "buckets"]),
    ("QueryShapeBucket", &["label", "count"]),
    ("Events", &["trial_views", "match_requests"]),
];

/// HTTP methods a path item may document.
const METHODS: &[&str] = &[
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];

/// Everything this test needs from the spec.
#[derive(Debug, Default)]
struct Spec {
    /// `info.title`.
    title: Option<String>,
    /// Documented path -> documented methods.
    paths: BTreeMap<String, BTreeSet<String>>,
    /// Every schema name defined under `components/schemas`.
    schemas: BTreeSet<String>,
    /// Schema name -> property names.
    schema_properties: BTreeMap<String, BTreeSet<String>>,
    /// (path, method) -> schema referenced by its 200 response body.
    success_schemas: BTreeMap<(String, String), String>,
    /// Path+method pairs that document at least one security requirement.
    secured_routes: BTreeSet<(String, String)>,
}

impl Spec {
    /// Scans the YAML with an indentation stack.
    ///
    /// Only mapping keys are tracked: sequences are opaque (a `- key: value`
    /// item is read as `key` at the dash indent) and block scalar bodies
    /// (descriptions, examples) are skipped, which is all this test needs.
    fn parse(text: &str) -> Self {
        let mut spec = Self::default();
        let mut stack: Vec<(usize, String)> = Vec::new();
        let lines: Vec<&str> = text.lines().collect();
        let mut index = 0;
        while index < lines.len() {
            let raw = lines[index];
            index += 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let indent = raw.len() - raw.trim_start().len();
            while stack.last().is_some_and(|(top, _)| *top >= indent) {
                stack.pop();
            }
            let content = trimmed.strip_prefix("- ").unwrap_or(trimmed);
            let Some((raw_key, raw_value)) = content.split_once(':') else {
                continue;
            };
            let key = unquote(raw_key.trim()).to_string();
            let value = raw_value.trim();
            if is_block_scalar(value) {
                index = skip_block_scalar(&lines, index, indent);
                stack.push((indent, key));
                continue;
            }
            spec.record(&stack, &key, value);
            stack.push((indent, key));
        }
        spec
    }

    /// Stores what one mapping line contributes, using the enclosing keys.
    fn record(&mut self, stack: &[(usize, String)], key: &str, value: &str) {
        let scope: Vec<&str> = stack.iter().map(|(_, key)| key.as_str()).collect();
        if scope == ["info"] && key == "title" {
            self.title = Some(unquote(value).to_string());
        } else if scope == ["paths"] && key.starts_with('/') {
            self.paths.entry(key.to_string()).or_default();
        } else if scope.len() == 2 && scope[0] == "paths" && METHODS.contains(&key) {
            self.paths
                .entry(scope[1].to_string())
                .or_default()
                .insert(key.to_string());
        } else if scope == ["components", "schemas"] {
            self.schemas.insert(key.to_string());
        } else if scope.len() == 4
            && scope[0] == "paths"
            && scope[3] == "security"
            && METHODS.contains(&scope[2])
        {
            // `- AdminBearer: []` under `get: security:` marks the route as
            // authenticated.
            self.secured_routes
                .insert((scope[1].to_string(), scope[2].to_string()));
        } else if scope.len() == 4
            && scope[0] == "components"
            && scope[1] == "schemas"
            && scope[3] == "properties"
        {
            self.schema_properties
                .entry(scope[2].to_string())
                .or_default()
                .insert(key.to_string());
        } else if scope.len() >= 6
            && scope[0] == "paths"
            && scope[3] == "responses"
            && scope[4] == "200"
            && scope.last() == Some(&"schema")
            && key == "$ref"
            && let Some(name) = unquote(value).strip_prefix("#/components/schemas/")
        {
            self.success_schemas.insert(
                (scope[1].to_string(), scope[2].to_string()),
                name.to_string(),
            );
        }
    }
}

/// Reads the spec from the workspace `docs/api` directory.
fn spec_text() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/api/openapi.yaml");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// Strips one layer of matching single or double quotes.
fn unquote(text: &str) -> &str {
    let text = text.trim();
    for quote in ['\'', '"'] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            return inner;
        }
    }
    text
}

/// Whether a mapping value opens a block scalar (`|` or `>`, with optional
/// chomping indicator).
fn is_block_scalar(value: &str) -> bool {
    matches!(value, "|" | ">" | "|-" | ">-" | "|+" | ">+")
}

/// Skips a block scalar body: blank lines and lines indented deeper than the
/// key that opened it.
fn skip_block_scalar(lines: &[&str], mut index: usize, key_indent: usize) -> usize {
    while index < lines.len() {
        let line = lines[index];
        if line.trim().is_empty() {
            index += 1;
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent <= key_indent {
            break;
        }
        index += 1;
    }
    index
}

/// The path+method pairs the router registers.
fn router_routes() -> BTreeSet<(String, String)> {
    ROUTER_ROUTES
        .iter()
        .map(|(path, method)| ((*path).to_string(), (*method).to_string()))
        .collect()
}

/// The path+method pairs the spec documents.
fn documented_routes(spec: &Spec) -> BTreeSet<(String, String)> {
    spec.paths
        .iter()
        .flat_map(|(path, methods)| methods.iter().map(|method| (path.clone(), method.clone())))
        .collect()
}

/// Human-readable coverage table used in failure messages and reports.
fn coverage_table(
    routed: &BTreeSet<(String, String)>,
    documented: &BTreeSet<(String, String)>,
) -> String {
    let mut table = String::from("| path | method | router | spec |\n|---|---|---|---|\n");
    for (path, method) in routed.union(documented) {
        let _ = writeln!(
            table,
            "| {path} | {method} | {} | {} |",
            present(routed.contains(&(path.clone(), method.clone()))),
            present(documented.contains(&(path.clone(), method.clone()))),
        );
    }
    table
}

/// `yes`/`-` marker for the coverage table.
const fn present(value: bool) -> &'static str {
    if value { "yes" } else { "-" }
}

/// Asserts the documented 200 schema of every method of `path` has (or lacks)
/// a `safety` property.
fn assert_safety(spec: &Spec, path: &str, expected: bool) {
    let methods = spec
        .paths
        .get(path)
        .unwrap_or_else(|| panic!("path {path} not documented"));
    for method in methods {
        let key = (path.to_string(), method.clone());
        let schema = spec
            .success_schemas
            .get(&key)
            .unwrap_or_else(|| panic!("{method} {path}: no 200 response schema"));
        let has_safety = spec
            .schema_properties
            .get(schema)
            .is_some_and(|properties| properties.contains("safety"));
        assert_eq!(
            has_safety, expected,
            "{method} {path}: schema {schema} safety property"
        );
    }
}

#[test]
fn spec_matches_the_router() {
    let text = spec_text();
    let spec = Spec::parse(&text);

    assert_eq!(spec.title.as_deref(), Some(EXPECTED_TITLE), "info.title");

    let routed = router_routes();
    let documented = documented_routes(&spec);
    assert_eq!(
        documented,
        routed,
        "documented path+method pairs differ from the router\n{}",
        coverage_table(&routed, &documented)
    );

    // Every documented path is classified, so a new endpoint cannot slip in
    // unchecked for safety documentation.
    let classified: BTreeSet<&str> = SAFETY_PATHS
        .iter()
        .chain(TEXT_PATHS)
        .chain(FHIR_PATHS)
        .copied()
        .collect();
    let documented_paths: BTreeSet<&str> = spec.paths.keys().map(String::as_str).collect();
    assert_eq!(
        classified, documented_paths,
        "every documented path must be classified as safety-carrying or plain text"
    );

    for (path, method) in &routed {
        let schema = spec
            .success_schemas
            .get(&(path.clone(), method.clone()))
            .unwrap_or_else(|| panic!("{method} {path}: no 200 response schema documented"));
        assert!(
            spec.schemas.contains(schema),
            "{method} {path}: 200 schema {schema} is not defined under components/schemas"
        );
    }

    for path in SAFETY_PATHS {
        assert_safety(&spec, path, true);
    }
    for path in TEXT_PATHS {
        assert_safety(&spec, path, false);
    }
    for path in FHIR_PATHS {
        assert_safety(&spec, path, false);
    }

    // The token-guarded routes must document the requirement, and nothing else
    // may claim one: losing a `security:` block fails here instead of shipping
    // a route whose authentication silently disappeared from the spec.
    let expected_secured: BTreeSet<(String, String)> = AUTHENTICATED_ROUTES
        .iter()
        .map(|(path, method)| ((*path).to_string(), (*method).to_string()))
        .collect();
    assert_eq!(
        spec.secured_routes, expected_secured,
        "documented security requirements differ from the authenticated routes"
    );

    // `expand` is a process-wide `--expand` flag, not a search parameter.
    assert!(
        !text.contains("#/components/parameters/Expand"),
        "search must not document an expand query parameter"
    );
}

#[test]
fn spec_documents_the_current_response_shapes() {
    let spec = Spec::parse(&spec_text());
    for (schema, required) in REQUIRED_PROPERTIES {
        let properties = spec
            .schema_properties
            .get(*schema)
            .unwrap_or_else(|| panic!("schema {schema} not documented"));
        for property in *required {
            assert!(
                properties.contains(*property),
                "schema {schema} lacks property {property}"
            );
        }
    }
}

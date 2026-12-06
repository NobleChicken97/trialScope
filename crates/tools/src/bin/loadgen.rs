//! Open-loop HTTP load generator for the browsPriv server.
//!
//! Requests are scheduled at a fixed arrival rate: a slow response never
//! delays the next arrival, so latency percentiles are not distorted by
//! coordinated omission. Every request records its latency from send to full
//! response, and the tool prints a JSON summary (`count`, `errors`, `p50`,
//! `p95`, `p99`, `p999`, `max`, `qps`, mean in-flight requests).
//!
//! The generator speaks plain HTTP/1.1 over std TCP with one keep-alive
//! connection per worker thread; no async runtime is involved.
//!
//! Usage: `loadgen --mix queries.txt [--addr 127.0.0.1:8080] [--rate 10]
//! [--duration 10] [--concurrency 16] [--k 10]`

use std::collections::{BTreeMap, VecDeque};
use std::env;
use std::error::Error;
use std::fmt::Write as FmtWrite;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;

/// Default server address.
const DEFAULT_ADDR: &str = "127.0.0.1:8080";
/// Default arrival rate in requests per second.
const DEFAULT_RATE: f64 = 10.0;
/// Default test duration in seconds.
const DEFAULT_DURATION: f64 = 10.0;
/// Default bound on concurrent in-flight requests.
const DEFAULT_CONCURRENCY: usize = 16;
/// Default number of results requested per search.
const DEFAULT_K: usize = 10;
/// Connect, read and write timeout for one socket operation.
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Request path served by the load generator.
const SEARCH_PATH: &str = "/api/v1/search";

/// Parsed command-line arguments.
struct Args {
    /// Server address to connect to.
    addr: String,
    /// Fixed arrival rate in requests per second.
    rate: f64,
    /// Test duration in seconds.
    duration: f64,
    /// Maximum number of requests in flight at once.
    concurrency: usize,
    /// Query mix: one query per line.
    mix: PathBuf,
    /// Number of results requested per search.
    k: usize,
}

/// Parses `--flag value` pairs, rejecting unknown flags and invalid values.
fn parse_args() -> Result<Args, String> {
    let mut addr = DEFAULT_ADDR.to_owned();
    let mut rate = DEFAULT_RATE;
    let mut duration = DEFAULT_DURATION;
    let mut concurrency = DEFAULT_CONCURRENCY;
    let mut mix = None;
    let mut k = DEFAULT_K;

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--addr" => addr = value,
            "--rate" => rate = parse_positive_f64(&value, "--rate")?,
            "--duration" => duration = parse_positive_f64(&value, "--duration")?,
            "--concurrency" => concurrency = parse_positive(&value, "--concurrency")?,
            "--mix" => mix = Some(PathBuf::from(value)),
            "--k" => k = parse_positive(&value, "--k")?,
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if !rate.is_finite() || rate <= 0.0 {
        return Err("--rate must be a positive number".to_owned());
    }
    if !duration.is_finite() || duration <= 0.0 {
        return Err("--duration must be a positive number".to_owned());
    }
    if concurrency == 0 {
        return Err("--concurrency must be positive".to_owned());
    }
    if k == 0 {
        return Err("--k must be positive".to_owned());
    }

    Ok(Args {
        addr,
        rate,
        duration,
        concurrency,
        mix: mix.ok_or("missing --mix")?,
        k,
    })
}

/// Parses a positive integer value for `flag`.
fn parse_positive(value: &str, flag: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|_| format!("invalid {flag}: {value}"))
        .and_then(|parsed| {
            if parsed == 0 {
                Err(format!("{flag} must be positive"))
            } else {
                Ok(parsed)
            }
        })
}

/// Parses a positive floating-point value for `flag`.
fn parse_positive_f64(value: &str, flag: &str) -> Result<f64, String> {
    let parsed = value
        .parse::<f64>()
        .map_err(|_| format!("invalid {flag}: {value}"))?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return Err(format!("{flag} must be a positive number"));
    }
    Ok(parsed)
}

/// Reads the query mix, one query per line, skipping blank lines.
fn read_mix(path: &PathBuf) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let queries: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if queries.is_empty() {
        return Err(format!("{}: query mix is empty", path.display()));
    }
    Ok(queries)
}

/// One scheduled request: when it was due, and what to send.
struct Job {
    /// Arrival time the open-loop schedule assigned to this request.
    scheduled: Instant,
    /// Query text.
    query: String,
}

/// Shared work queue between the scheduler and the worker threads.
struct Queue {
    /// Jobs waiting to be sent plus the closed flag.
    state: Mutex<QueueState>,
    /// Signalled whenever a job arrives or the queue closes.
    ready: Condvar,
}

/// Mutex-guarded part of [`Queue`].
struct QueueState {
    /// Jobs not yet picked up by a worker.
    jobs: VecDeque<Job>,
    /// Set by the scheduler once no more jobs will arrive.
    closed: bool,
}

impl Queue {
    /// Creates an empty, open queue.
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                jobs: VecDeque::new(),
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }

    /// Adds a job and wakes one waiting worker.
    fn push(&self, job: Job) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.jobs.push_back(job);
        drop(state);
        self.ready.notify_one();
    }

    /// Marks the queue closed: once drained, [`Queue::pop`] returns `None`.
    fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed = true;
        drop(state);
        self.ready.notify_all();
    }

    /// Blocks until a job is available or the queue is closed and empty.
    fn pop(&self) -> Option<Job> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        loop {
            if let Some(job) = state.jobs.pop_front() {
                return Some(job);
            }
            if state.closed {
                return None;
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

/// One completed request: queueing delay, service latency and HTTP status.
#[derive(Clone, Copy)]
struct Sample {
    /// Time between the scheduled arrival and the actual send.
    queue_wait: Duration,
    /// Time between the send and the full response.
    latency: Duration,
    /// HTTP status, or `None` for a transport error.
    status: Option<u16>,
}

/// A keep-alive HTTP connection with its unparsed read buffer.
struct Connection {
    /// TCP stream to the server.
    stream: TcpStream,
    /// Bytes read past the end of the previous response.
    buffer: Vec<u8>,
}

impl Connection {
    /// Opens a TCP connection with timeouts and `TCP_NODELAY` set.
    fn connect(addr: SocketAddr) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&addr, IO_TIMEOUT)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        Ok(Self {
            stream,
            buffer: Vec::new(),
        })
    }
}

/// Worker loop: pull jobs until the queue closes, keeping one connection.
fn worker(addr: SocketAddr, k: usize, queue: &Queue, samples: &Mutex<Vec<Sample>>) {
    let mut connection: Option<Connection> = None;
    while let Some(job) = queue.pop() {
        let picked = Instant::now();
        let queue_wait = picked.saturating_duration_since(job.scheduled);

        if connection.is_none() {
            connection = Connection::connect(addr).ok();
        }

        // Latency is measured from the send to the full response; connection
        // setup and queueing are reported separately (queue_wait).
        let sent = Instant::now();
        let outcome = match connection.as_mut() {
            Some(conn) => roundtrip(conn, addr, &job.query, k),
            None => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "connect failed",
            )),
        };
        let latency = sent.elapsed();

        let status = match outcome {
            Ok((status, keep_alive)) if keep_alive => Some(status),
            Ok((status, _)) => {
                connection = None;
                Some(status)
            }
            Err(_) => {
                connection = None;
                None
            }
        };
        let sample = Sample {
            queue_wait,
            latency,
            status,
        };
        samples
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(sample);
    }
}

/// Sends one search request and reads the complete response.
fn roundtrip(
    conn: &mut Connection,
    addr: SocketAddr,
    query: &str,
    k: usize,
) -> io::Result<(u16, bool)> {
    let path = format!("{SEARCH_PATH}?q={}&k={k}", percent_encode(query));
    let host = format!("{}:{}", addr.ip(), addr.port());
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: keep-alive\r\n\r\n");
    conn.stream.write_all(request.as_bytes())?;
    conn.stream.flush()?;
    read_response(&mut conn.stream, &mut conn.buffer)
}

/// Reads one HTTP/1.1 response, returning its status and keep-alive flag.
fn read_response(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> io::Result<(u16, bool)> {
    let header_end = loop {
        if let Some(position) = find(buffer, b"\r\n\r\n") {
            break position + 4;
        }
        fill(stream, buffer)?;
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
    buffer.drain(..header_end);

    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad status line"))?;

    let mut content_length = None;
    let mut chunked = false;
    let mut keep_alive = true;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        match name.as_str() {
            "content-length" => content_length = value.parse::<usize>().ok(),
            "transfer-encoding" if value.contains("chunked") => chunked = true,
            "connection" if value.contains("close") => keep_alive = false,
            _ => {}
        }
    }

    if status == 204 || status == 304 {
        return Ok((status, keep_alive));
    }
    if chunked {
        read_chunked(stream, buffer)?;
    } else if let Some(length) = content_length {
        while buffer.len() < length {
            fill(stream, buffer)?;
        }
        buffer.drain(..length);
    } else {
        // No framing information: the body runs until the server closes.
        loop {
            let mut chunk = [0_u8; 8192];
            let read = stream.read(&mut chunk)?;
            if read == 0 {
                break;
            }
        }
        buffer.clear();
        return Ok((status, false));
    }
    Ok((status, keep_alive))
}

/// Reads a chunked body, including the terminating zero chunk.
fn read_chunked(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> io::Result<()> {
    loop {
        let line_end = loop {
            if let Some(position) = find(buffer, b"\r\n") {
                break position;
            }
            fill(stream, buffer)?;
        };
        let line = String::from_utf8_lossy(&buffer[..line_end]).into_owned();
        let size_text = line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
        let body_start = line_end + 2;
        while buffer.len() < body_start + size + 2 {
            fill(stream, buffer)?;
        }
        buffer.drain(..body_start + size + 2);
        if size == 0 {
            return Ok(());
        }
    }
}

/// Reads more bytes into `buffer`, failing on EOF.
fn fill(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> io::Result<()> {
    let mut chunk = [0_u8; 8192];
    let read = stream.read(&mut chunk)?;
    if read == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    buffer.extend_from_slice(&chunk[..read]);
    Ok(())
}

/// Finds the first occurrence of `needle` in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Percent-encodes a query for a URL query string (`%20` for spaces).
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Number of arrivals for `rate` requests per second over `duration` seconds.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn arrivals(rate: f64, duration: f64) -> usize {
    let count = (rate * duration).round();
    if count < 1.0 { 1 } else { count as usize }
}

/// Target offsets of every arrival from the start, at a fixed rate.
#[allow(clippy::cast_precision_loss)]
fn schedule_offsets(rate: f64, duration: f64) -> Vec<Duration> {
    (0..arrivals(rate, duration))
        .map(|i| Duration::from_secs_f64(i as f64 / rate))
        .collect()
}

/// Nearest-rank percentile over ascending sorted samples.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn percentile(sorted: &[f64], percent: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((percent / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// Runs the load test and prints the JSON summary.
fn run(args: &Args) -> Result<(), Box<dyn Error>> {
    let queries = read_mix(&args.mix)?;
    let addr = args
        .addr
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| format!("cannot resolve {}", args.addr))?;
    let offsets = schedule_offsets(args.rate, args.duration);

    let queue = Queue::new();
    let samples = Mutex::new(Vec::new());
    let start = Instant::now();
    thread::scope(|scope| {
        for _ in 0..args.concurrency {
            scope.spawn(|| worker(addr, args.k, &queue, &samples));
        }
        for (i, offset) in offsets.iter().enumerate() {
            let target = start + *offset;
            if let Some(wait) = target.checked_duration_since(Instant::now()) {
                thread::sleep(wait);
            }
            queue.push(Job {
                scheduled: target,
                query: queries[i % queries.len()].clone(),
            });
        }
        queue.close();
    });
    let elapsed = start.elapsed();

    let samples = samples
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    summarize(&samples, args, elapsed, queries.len())
}

/// Builds and prints the JSON summary from the collected samples.
#[allow(clippy::cast_precision_loss)]
fn summarize(
    samples: &[Sample],
    args: &Args,
    elapsed: Duration,
    mix_size: usize,
) -> Result<(), Box<dyn Error>> {
    let mut latencies: Vec<f64> = samples
        .iter()
        .filter(|sample| {
            sample
                .status
                .is_some_and(|status| (200..300).contains(&status))
        })
        .map(|sample| sample.latency.as_secs_f64() * 1000.0)
        .collect();
    latencies.sort_by(f64::total_cmp);

    let mut statuses: BTreeMap<u16, u64> = BTreeMap::new();
    for sample in samples {
        if let Some(status) = sample.status {
            *statuses.entry(status).or_insert(0) += 1;
        }
    }
    let transport_errors = samples.iter().filter(|s| s.status.is_none()).count();
    let count = latencies.len();
    let errors = samples.len() - count;
    let busy: f64 = samples.iter().map(|s| s.latency.as_secs_f64()).sum();
    // The run window is at least the scheduled duration: a healthy run finishes
    // its last response just after the last arrival, an overloaded run drains
    // past it. Dividing by the window keeps "QPS achieved" comparable to the
    // target instead of inflating it when the last arrival comes early.
    let wall = elapsed.as_secs_f64().max(args.duration).max(f64::EPSILON);

    let mean_ms = if latencies.is_empty() {
        0.0
    } else {
        latencies.iter().sum::<f64>() / latencies.len() as f64
    };
    let max_queue_wait_ms = samples
        .iter()
        .map(|s| s.queue_wait.as_secs_f64() * 1000.0)
        .fold(0.0_f64, f64::max);

    let summary = json!({
        "target_rate_rps": args.rate,
        "duration_s": args.duration,
        "concurrency": args.concurrency,
        "mix_size": mix_size,
        "scheduled": samples.len(),
        "count": count,
        "errors": errors,
        "transport_errors": transport_errors,
        "statuses": statuses,
        "p50_ms": percentile(&latencies, 50.0),
        "p95_ms": percentile(&latencies, 95.0),
        "p99_ms": percentile(&latencies, 99.0),
        "p999_ms": percentile(&latencies, 99.9),
        "max_ms": latencies.last().copied().unwrap_or(0.0),
        "mean_ms": mean_ms,
        "qps": samples.len() as f64 / wall,
        "mean_inflight": busy / wall,
        "max_queue_wait_ms": max_queue_wait_ms,
        "elapsed_s": wall,
    });
    println!("{}", serde_json::to_string(&summary)?);
    Ok(())
}

/// Entry point: parse arguments, run the test.
fn main() -> Result<(), Box<dyn Error>> {
    let args = parse_args().map_err(|message| {
        format!(
            "{message}\nusage: loadgen --mix FILE [--addr HOST:PORT] [--rate RPS] \
             [--duration SECS] [--concurrency N] [--k N]"
        )
    })?;
    run(&args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn percentiles_match_hand_computed_nearest_rank() {
        let samples = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        // rank = ceil(p/100 * 10), index = rank - 1.
        assert_eq!(percentile(&samples, 50.0), 5.0);
        assert_eq!(percentile(&samples, 95.0), 10.0);
        assert_eq!(percentile(&samples, 99.0), 10.0);
        assert_eq!(percentile(&samples, 99.9), 10.0);
        assert_eq!(percentile(&samples, 0.0), 1.0);
        assert_eq!(percentile(&samples, 100.0), 10.0);
    }

    #[test]
    fn percentiles_on_small_samples() {
        let samples = [10.0, 20.0, 30.0, 40.0];
        // rank = ceil(p/100 * 4): p50 -> 2 (index 1), p75 -> 3 (index 2).
        assert_eq!(percentile(&samples, 25.0), 10.0);
        assert_eq!(percentile(&samples, 50.0), 20.0);
        assert_eq!(percentile(&samples, 75.0), 30.0);
        assert_eq!(percentile(&samples, 100.0), 40.0);
    }

    #[test]
    fn percentiles_of_no_samples_are_zero() {
        assert_eq!(percentile(&[], 50.0), 0.0);
        assert_eq!(percentile(&[], 99.9), 0.0);
    }

    #[test]
    fn arrival_schedule_is_fixed_and_does_not_drift() {
        let offsets = schedule_offsets(10.0, 1.0);
        assert_eq!(offsets.len(), 10);
        for (i, offset) in offsets.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let expected = i as f64 / 10.0;
            assert!((offset.as_secs_f64() - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn arrival_count_rounds_and_has_a_floor() {
        assert_eq!(arrivals(10.0, 30.0), 300);
        assert_eq!(arrivals(0.5, 1.0), 1);
        // 100 rps for 1 ms rounds to zero arrivals, floored to one.
        assert_eq!(arrivals(100.0, 0.001), 1);
    }

    #[test]
    fn queue_hands_jobs_out_in_order_then_closes() {
        let queue = Arc::new(Queue::new());
        queue.push(Job {
            scheduled: Instant::now(),
            query: "first".to_owned(),
        });
        queue.push(Job {
            scheduled: Instant::now(),
            query: "second".to_owned(),
        });
        queue.close();
        assert_eq!(queue.pop().map(|job| job.query), Some("first".to_owned()));
        assert_eq!(queue.pop().map(|job| job.query), Some("second".to_owned()));
        assert!(queue.pop().is_none());
    }

    #[test]
    fn percent_encoding_covers_spaces_and_reserved_bytes() {
        assert_eq!(percent_encode("diabetes type 2"), "diabetes%20type%202");
        assert_eq!(percent_encode("HER2-positive"), "HER2-positive");
        assert_eq!(percent_encode("cafe\u{301}"), "cafe%CC%81");
        assert_eq!(percent_encode("a&b=c"), "a%26b%3Dc");
        assert_eq!(percent_encode("caf\u{e9}"), "caf%C3%A9");
    }
}

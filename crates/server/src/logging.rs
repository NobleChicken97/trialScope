//! Tiny single-line JSON logger.
//!
//! PRD section 15.6 asks for structured logs with request IDs and explicit
//! redaction of user text. The formatter here is std-only: one JSON object per
//! line with the fixed fields `ts`, `level`, `msg`, `route`, `status`,
//! `took_ms` and `request_id`, plus optional numeric or text extras.
//!
//! Callers decide what goes in an event. Request logging only ever passes the
//! matched route pattern, the status code, the duration and the request ID -
//! never query text, never profile text, never a raw path or peer address.

use std::fmt;
use std::fmt::Write as _;
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds in a day, used by the timestamp conversion.
const SECONDS_PER_DAY: u64 = 86_400;

/// Severity of a log event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Normal operation.
    Info,
    /// Recoverable problem, such as a rate-limited request.
    Warn,
    /// Failed operation.
    Error,
}

impl Level {
    /// Lowercase wire name.
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }
}

/// Extra field value attached to an event.
#[derive(Debug, Clone)]
enum Field {
    /// Unquoted JSON number.
    Number(u64),
    /// JSON string.
    Text(String),
}

/// One structured log event, built with chained setters.
#[derive(Debug, Clone)]
pub struct LogEvent {
    /// Severity.
    level: Level,
    /// Short event name.
    msg: &'static str,
    /// Matched route pattern.
    route: Option<String>,
    /// HTTP status code.
    status: Option<u16>,
    /// Wall-clock duration in milliseconds.
    took_ms: Option<u64>,
    /// Request correlation ID.
    request_id: Option<String>,
    /// Additional fields, in insertion order.
    fields: Vec<(&'static str, Field)>,
}

impl LogEvent {
    /// An event at [`Level::Info`].
    #[must_use]
    pub fn info(msg: &'static str) -> Self {
        Self::new(Level::Info, msg)
    }

    /// An event at [`Level::Warn`].
    #[must_use]
    pub fn warn(msg: &'static str) -> Self {
        Self::new(Level::Warn, msg)
    }

    /// An event at [`Level::Error`].
    #[must_use]
    pub fn error(msg: &'static str) -> Self {
        Self::new(Level::Error, msg)
    }

    /// An event with an explicit level.
    #[must_use]
    pub fn new(level: Level, msg: &'static str) -> Self {
        Self {
            level,
            msg,
            route: None,
            status: None,
            took_ms: None,
            request_id: None,
            fields: Vec::new(),
        }
    }

    /// Sets the matched route pattern.
    #[must_use]
    pub fn route(mut self, route: &str) -> Self {
        self.route = Some(route.to_owned());
        self
    }

    /// Sets the HTTP status code.
    #[must_use]
    pub fn status(mut self, status: u16) -> Self {
        self.status = Some(status);
        self
    }

    /// Sets the duration in milliseconds.
    #[must_use]
    pub fn took_ms(mut self, took_ms: u64) -> Self {
        self.took_ms = Some(took_ms);
        self
    }

    /// Sets the request correlation ID.
    #[must_use]
    pub fn request_id(mut self, request_id: &str) -> Self {
        self.request_id = Some(request_id.to_owned());
        self
    }

    /// Attaches a numeric extra field.
    #[must_use]
    pub fn field_u64(mut self, key: &'static str, value: u64) -> Self {
        self.fields.push((key, Field::Number(value)));
        self
    }

    /// Attaches a text extra field.
    #[must_use]
    pub fn field_text(mut self, key: &'static str, value: &str) -> Self {
        self.fields.push((key, Field::Text(value.to_owned())));
        self
    }

    /// Renders the event as one JSON object on one line (no trailing newline).
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(160);
        out.push_str("{\"ts\":\"");
        out.push_str(&timestamp());
        out.push_str("\",\"level\":\"");
        out.push_str(self.level.as_str());
        out.push_str("\",\"msg\":\"");
        escape_json(self.msg, &mut out);
        out.push('"');

        if let Some(route) = &self.route {
            push_text(&mut out, "route", route);
        }
        if let Some(status) = self.status {
            push_number(&mut out, "status", u64::from(status));
        }
        if let Some(took_ms) = self.took_ms {
            push_number(&mut out, "took_ms", took_ms);
        }
        if let Some(request_id) = &self.request_id {
            push_text(&mut out, "request_id", request_id);
        }
        for (key, field) in &self.fields {
            match field {
                Field::Number(value) => push_number(&mut out, key, *value),
                Field::Text(value) => push_text(&mut out, key, value),
            }
        }

        out.push('}');
        out
    }
}

/// Appends `,"key":"value"`, escaping the value.
fn push_text(out: &mut String, key: &str, value: &str) {
    out.push(',');
    out.push('"');
    out.push_str(key);
    out.push_str("\":\"");
    escape_json(value, out);
    out.push('"');
}

/// Appends `,"key":value`.
fn push_number(out: &mut String, key: &str, value: u64) {
    out.push(',');
    out.push('"');
    out.push_str(key);
    out.push_str("\":");
    out.push_str(&value.to_string());
}

/// Escapes a string for a JSON string literal.
fn escape_json(value: &str, out: &mut String) {
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
}

/// Current UTC time as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let days = i64::try_from(now.as_secs() / SECONDS_PER_DAY).unwrap_or(i64::MAX);
    let seconds_of_day = now.as_secs() % SECONDS_PER_DAY;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = seconds_of_day % 3600 / 60;
    let second = seconds_of_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:03}Z",
        now.subsec_millis()
    )
}

/// Converts days since the Unix epoch to a proleptic Gregorian (year, month,
/// day). Howard Hinnant's `civil_from_days` algorithm, shifted to 1970.
fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097; // [0, 146096]
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365; // [0, 399]
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100); // [0, 365]
    let month_prime = (5 * day_of_year + 2) / 153; // [0, 11]
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1; // [1, 31]
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    }; // [1, 12]
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// A thread-safe JSON log sink, cheap to clone and share.
#[derive(Clone)]
pub struct Logger {
    /// Destination the rendered lines are written to.
    sink: Arc<Mutex<Box<dyn Write + Send>>>,
}

impl fmt::Debug for Logger {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Logger").finish_non_exhaustive()
    }
}

impl Default for Logger {
    fn default() -> Self {
        Self::stdout()
    }
}

impl Logger {
    /// A logger writing to standard output.
    #[must_use]
    pub fn stdout() -> Self {
        Self::with_writer(std::io::stdout())
    }

    /// A logger writing to an arbitrary sink, such as [`LogBuffer`] in tests.
    #[must_use]
    pub fn with_writer(writer: impl Write + Send + 'static) -> Self {
        Self {
            sink: Arc::new(Mutex::new(Box::new(writer))),
        }
    }

    /// Writes one event as a single JSON line and flushes the sink.
    pub fn event(&self, event: &LogEvent) {
        let line = event.to_json();
        let mut sink = self.sink.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = writeln!(sink, "{line}");
        let _ = sink.flush();
    }
}

/// Per-request context handed to handlers: the request ID and the logger.
#[derive(Clone, Debug)]
pub struct RequestContext {
    /// Correlation ID, from `X-Request-Id` or the process counter.
    pub request_id: String,
    /// Logger the request's events go to.
    pub logger: Logger,
}

/// In-memory log sink for tests.
#[derive(Clone, Default)]
pub struct LogBuffer {
    /// Bytes written so far.
    bytes: Arc<Mutex<Vec<u8>>>,
}

impl LogBuffer {
    /// A logger that writes into this buffer.
    #[must_use]
    pub fn logger(&self) -> Logger {
        Logger::with_writer(self.clone())
    }

    /// Everything written so far, as UTF-8.
    #[must_use]
    pub fn contents(&self) -> String {
        let bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl std::io::Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut bytes = self.bytes.lock().unwrap_or_else(PoisonError::into_inner);
        bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Level, LogBuffer, LogEvent};

    #[test]
    fn event_renders_one_json_line_with_escaped_fields() {
        let buffer = LogBuffer::default();
        let logger = buffer.logger();
        logger.event(
            &LogEvent::warn("request")
                .route("/api/v1/search")
                .status(429)
                .took_ms(7)
                .request_id("req-1")
                .field_u64("trials", 12)
                .field_text("note", "a \"quoted\" \\ value\nsecond line"),
        );

        let contents = buffer.contents();
        assert_eq!(contents.lines().count(), 1, "{contents}");
        assert!(contents.ends_with('\n'));
        let value: serde_json::Value =
            serde_json::from_str(contents.trim_end()).expect("valid JSON line");
        assert_eq!(value["level"], "warn");
        assert_eq!(value["msg"], "request");
        assert_eq!(value["route"], "/api/v1/search");
        assert_eq!(value["status"], 429);
        assert_eq!(value["took_ms"], 7);
        assert_eq!(value["request_id"], "req-1");
        assert_eq!(value["trials"], 12);
        assert_eq!(value["note"], "a \"quoted\" \\ value\nsecond line");
        let ts = value["ts"].as_str().expect("timestamp");
        assert_eq!(ts.len(), 24, "{ts}");
        assert_eq!(&ts[4..5], "-");
        assert_eq!(&ts[7..8], "-");
        assert_eq!(&ts[10..11], "T");
        assert_eq!(&ts[13..14], ":");
        assert_eq!(&ts[16..17], ":");
        assert_eq!(&ts[19..20], ".");
        assert!(ts.ends_with('Z'), "{ts}");
        assert!(ts[..4].chars().all(|c| c.is_ascii_digit()));
    }

    #[test]
    fn minimal_event_has_only_the_required_fields() {
        let event = LogEvent::info("ready");
        let value: serde_json::Value = serde_json::from_str(&event.to_json()).expect("JSON");
        let object = value.as_object().expect("object");
        assert_eq!(object.len(), 3, "{value}");
        assert_eq!(value["level"], "info");
        assert_eq!(value["msg"], "ready");
        assert!(
            LogEvent::error("x")
                .to_json()
                .contains("\"level\":\"error\"")
        );
        assert!(LogEvent::info("x").to_json().contains("\"level\":\"info\""));
        assert!(
            LogEvent::new(Level::Warn, "x")
                .to_json()
                .contains("\"level\":\"warn\"")
        );
    }
}

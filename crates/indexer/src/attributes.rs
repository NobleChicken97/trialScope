//! Columnar attribute columns indexed by document id.
//!
//! Fixed-width arrays stored beside the inverted index so filters evaluate in
//! a tight loop (PRD section 7.3, formats.md section 3). The data file layout
//! is:
//!
//! ```text
//! [header]   magic "BPAT", format version u32, doc count u32
//! [columns]  age_min_days u32, age_max_days u32, sex u8, status u8,
//!            phase u16, start_date_days i32, enrollment u32
//! [footer]   CRC-32 of every byte before it
//! ```
//!
//! One row ([`ROW_SIZE`] bytes) per document id, little-endian. A small
//! `key=value` manifest beside the data file records the counts and checksum.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use serde_json::Value;

use browspriv_engine::crc32;

/// Magic number at the start of an attribute data file.
pub const ATTRIBUTES_MAGIC: [u8; 4] = *b"BPAT";

/// Attribute column format version written by this build.
pub const ATTRIBUTES_FORMAT_VERSION: u32 = 1;

/// File name of the attribute columns inside an index directory.
pub const ATTRIBUTES_FILE: &str = "attributes.bpat";

/// File name of the attribute manifest inside an index directory.
pub const ATTRIBUTES_MANIFEST_FILE: &str = "attributes.manifest.txt";

/// Header size in bytes: magic, version, doc count.
pub const HEADER_SIZE: usize = 12;

/// Footer size in bytes: the CRC-32.
pub const FOOTER_SIZE: usize = 4;

/// Bytes per document: the sum of the column widths.
pub const ROW_SIZE: usize = 4 + 4 + 1 + 1 + 2 + 4 + 4;

/// Sentinel stored for an absent age bound (`0xFFFFFFFF`).
pub const AGE_ABSENT: u32 = u32::MAX;

/// Sex code: absent or unrecognized.
pub const SEX_UNKNOWN: u8 = 0;
/// Sex code: female only.
pub const SEX_FEMALE: u8 = 1;
/// Sex code: male only.
pub const SEX_MALE: u8 = 2;
/// Sex code: both sexes accepted (`ALL`).
pub const SEX_ALL: u8 = 3;

/// Status code: absent, registry `UNKNOWN`, or unrecognized.
pub const STATUS_UNKNOWN: u8 = 0;
/// Status code: active, not recruiting.
pub const STATUS_ACTIVE_NOT_RECRUITING: u8 = 1;
/// Status code: approved for marketing.
pub const STATUS_APPROVED_FOR_MARKETING: u8 = 2;
/// Status code: available.
pub const STATUS_AVAILABLE: u8 = 3;
/// Status code: completed.
pub const STATUS_COMPLETED: u8 = 4;
/// Status code: enrolling by invitation.
pub const STATUS_ENROLLING_BY_INVITATION: u8 = 5;
/// Status code: not yet recruiting.
pub const STATUS_NOT_YET_RECRUITING: u8 = 6;
/// Status code: no longer available.
pub const STATUS_NO_LONGER_AVAILABLE: u8 = 7;
/// Status code: recruiting.
pub const STATUS_RECRUITING: u8 = 8;
/// Status code: suspended.
pub const STATUS_SUSPENDED: u8 = 9;
/// Status code: temporarily not available.
pub const STATUS_TEMPORARILY_NOT_AVAILABLE: u8 = 10;
/// Status code: terminated.
pub const STATUS_TERMINATED: u8 = 11;
/// Status code: withdrawn.
pub const STATUS_WITHDRAWN: u8 = 12;
/// Status code: withheld.
pub const STATUS_WITHHELD: u8 = 13;

/// Phase bit: no phase recorded.
pub const PHASE_NONE: u16 = 0;
/// Phase bit: phase 1.
pub const PHASE_1: u16 = 1 << 0;
/// Phase bit: phase 2.
pub const PHASE_2: u16 = 1 << 1;
/// Phase bit: phase 3.
pub const PHASE_3: u16 = 1 << 2;
/// Phase bit: phase 4.
pub const PHASE_4: u16 = 1 << 3;
/// Phase bit: early phase 1.
pub const PHASE_EARLY_1: u16 = 1 << 4;
/// Phase bit: not applicable (`NA`).
pub const PHASE_NA: u16 = 1 << 5;

/// Registry status string to code, case-insensitive.
const STATUS_CODES: [(&str, u8); 13] = [
    ("ACTIVE_NOT_RECRUITING", STATUS_ACTIVE_NOT_RECRUITING),
    ("APPROVED_FOR_MARKETING", STATUS_APPROVED_FOR_MARKETING),
    ("AVAILABLE", STATUS_AVAILABLE),
    ("COMPLETED", STATUS_COMPLETED),
    ("ENROLLING_BY_INVITATION", STATUS_ENROLLING_BY_INVITATION),
    ("NOT_YET_RECRUITING", STATUS_NOT_YET_RECRUITING),
    ("NO_LONGER_AVAILABLE", STATUS_NO_LONGER_AVAILABLE),
    ("RECRUITING", STATUS_RECRUITING),
    ("SUSPENDED", STATUS_SUSPENDED),
    (
        "TEMPORARILY_NOT_AVAILABLE",
        STATUS_TEMPORARILY_NOT_AVAILABLE,
    ),
    ("TERMINATED", STATUS_TERMINATED),
    ("WITHDRAWN", STATUS_WITHDRAWN),
    ("WITHHELD", STATUS_WITHHELD),
];

const MANIFEST_FORMAT: &str = "browspriv-attributes-manifest";

/// Decoded attribute values of one document.
///
/// `None` means the value is absent (registry null or unparseable); the raw
/// columns store the sentinels documented on this module instead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttributeRow {
    /// Minimum age in days, absent when the registry gives no lower bound.
    pub age_min_days: Option<u32>,
    /// Maximum age in days, absent when the registry gives no upper bound.
    pub age_max_days: Option<u32>,
    /// Sex code ([`SEX_UNKNOWN`] when absent).
    pub sex: u8,
    /// Status code ([`STATUS_UNKNOWN`] when absent).
    pub status: u8,
    /// Phase bitmask ([`PHASE_NONE`] when absent).
    pub phase: u16,
    /// Start date as days since 1970-01-01, absent when missing.
    pub start_date_days: Option<i32>,
    /// Target enrollment, absent when missing.
    pub enrollment: Option<u32>,
}

impl AttributeRow {
    /// Extracts the attribute row of a parsed trial record.
    #[must_use]
    pub fn from_record(doc: &Value) -> Self {
        Self {
            age_min_days: optional_u32(doc, "min_age"),
            age_max_days: optional_u32(doc, "max_age"),
            sex: sex_code(doc.get("sex").and_then(Value::as_str)),
            status: status_code(doc.get("status").and_then(Value::as_str)),
            phase: phase_code(doc.get("phase").and_then(Value::as_str)),
            start_date_days: doc
                .get("start_date")
                .and_then(Value::as_str)
                .and_then(days_since_epoch),
            enrollment: optional_u32(doc, "enrollment"),
        }
    }
}

/// Reads an optional non-negative integer field as `u32`.
fn optional_u32(doc: &Value, key: &str) -> Option<u32> {
    u32::try_from(doc.get(key)?.as_u64()?).ok()
}

/// Maps a registry sex string to its code.
fn sex_code(value: Option<&str>) -> u8 {
    let Some(value) = value else {
        return SEX_UNKNOWN;
    };
    if value.eq_ignore_ascii_case("FEMALE") {
        SEX_FEMALE
    } else if value.eq_ignore_ascii_case("MALE") {
        SEX_MALE
    } else if value.eq_ignore_ascii_case("ALL") {
        SEX_ALL
    } else {
        SEX_UNKNOWN
    }
}

/// Maps a registry overall-status string to its code.
fn status_code(value: Option<&str>) -> u8 {
    let Some(value) = value else {
        return STATUS_UNKNOWN;
    };
    STATUS_CODES
        .iter()
        .find(|(name, _)| value.eq_ignore_ascii_case(name))
        .map_or(STATUS_UNKNOWN, |&(_, code)| code)
}

/// Maps a comma-joined registry phase string to a bitmask.
fn phase_code(value: Option<&str>) -> u16 {
    let Some(value) = value else {
        return PHASE_NONE;
    };
    let mut bits = PHASE_NONE;
    for token in value.split(',') {
        bits |= match token.trim().to_ascii_uppercase().as_str() {
            "PHASE1" => PHASE_1,
            "PHASE2" => PHASE_2,
            "PHASE3" => PHASE_3,
            "PHASE4" => PHASE_4,
            "EARLY_PHASE1" => PHASE_EARLY_1,
            "NA" => PHASE_NA,
            _ => PHASE_NONE,
        };
    }
    bits
}

/// Converts a partial ISO 8601 date (`YYYY`, `YYYY-MM` or `YYYY-MM-DD`) to days
/// since 1970-01-01.
///
/// Missing components default to the first day of the period. Returns `None`
/// for malformed or out-of-range dates. Note that 1970-01-01 maps to day `0`,
/// which the columns reserve for "absent"; v1 accepts that collision.
///
/// # Examples
///
/// ```
/// use browspriv_indexer::attributes::days_since_epoch;
///
/// assert_eq!(days_since_epoch("1970-01-01"), Some(0));
/// assert_eq!(days_since_epoch("2020-03-15"), Some(18_336));
/// assert_eq!(days_since_epoch("2020-13-01"), None);
/// ```
#[must_use]
pub fn days_since_epoch(date: &str) -> Option<i32> {
    let mut parts = date.trim().split('-');
    let year_text = parts.next()?;
    if year_text.len() != 4 || !year_text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year: i32 = year_text.parse().ok()?;
    let month: u32 = match parts.next() {
        Some(month) => month.parse().ok()?,
        None => 1,
    };
    let day: u32 = match parts.next() {
        Some(day) => day.parse().ok()?,
        None => 1,
    };
    if parts.next().is_some() || !(1..=9999).contains(&year) {
        return None;
    }
    if month == 0 || month > 12 || day == 0 || day > days_in_month(year, month) {
        return None;
    }

    let mut y = i64::from(year);
    let m = i64::from(month);
    let d = i64::from(day);
    if m <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let year_of_era = y - era * 400;
    let month_prime = (m + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + d - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    i32::try_from(days).ok()
}

/// Number of days in `month` of `year` (proleptic Gregorian).
fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

/// One fixed-width column set, in document-id order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Columns {
    /// Minimum age per document.
    age_min_days: Vec<u32>,
    /// Maximum age per document.
    age_max_days: Vec<u32>,
    /// Sex code per document.
    sex: Vec<u8>,
    /// Status code per document.
    status: Vec<u8>,
    /// Phase bitmask per document.
    phase: Vec<u16>,
    /// Start date per document.
    start_date_days: Vec<i32>,
    /// Enrollment per document.
    enrollment: Vec<u32>,
}

impl Columns {
    /// Number of rows.
    fn len(&self) -> usize {
        self.age_min_days.len()
    }
}

/// Accumulates attribute rows in document-id order.
#[derive(Debug, Default, Clone)]
pub struct AttributesBuilder {
    /// Columns collected so far.
    columns: Columns,
}

impl AttributesBuilder {
    /// Creates an empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one document's attributes; the row index is its doc id.
    pub fn push(&mut self, doc: &Value) {
        let row = AttributeRow::from_record(doc);
        self.columns
            .age_min_days
            .push(row.age_min_days.unwrap_or(AGE_ABSENT));
        self.columns
            .age_max_days
            .push(row.age_max_days.unwrap_or(AGE_ABSENT));
        self.columns.sex.push(row.sex);
        self.columns.status.push(row.status);
        self.columns.phase.push(row.phase);
        self.columns
            .start_date_days
            .push(row.start_date_days.unwrap_or(0));
        self.columns.enrollment.push(row.enrollment.unwrap_or(0));
    }

    /// Number of rows appended.
    #[must_use]
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Whether no rows have been appended.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Writes the columns and their manifest below `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributesError::Io`] when the files cannot be written and
    /// [`AttributesError::Corrupt`] when the row count does not fit `u32`.
    pub fn finish(self, dir: impl AsRef<Path>) -> Result<AttributesSummary, AttributesError> {
        let doc_count = u32::try_from(self.len())
            .map_err(|_| AttributesError::Corrupt("too many documents"))?;
        let mut bytes = Vec::with_capacity(HEADER_SIZE + self.len() * ROW_SIZE + FOOTER_SIZE);
        bytes.extend_from_slice(&ATTRIBUTES_MAGIC);
        bytes.extend_from_slice(&ATTRIBUTES_FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&doc_count.to_le_bytes());
        for value in &self.columns.age_min_days {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.columns.age_max_days {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&self.columns.sex);
        bytes.extend_from_slice(&self.columns.status);
        for value in &self.columns.phase {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.columns.start_date_days {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.columns.enrollment {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let checksum = crc32(&bytes);
        bytes.extend_from_slice(&checksum.to_le_bytes());

        let data_size =
            u64::try_from(bytes.len()).map_err(|_| AttributesError::Corrupt("data too large"))?;
        let manifest = AttributesManifest {
            format_version: ATTRIBUTES_FORMAT_VERSION,
            doc_count,
            data_size,
            data_crc32: checksum,
        };
        let dir = dir.as_ref();
        fs::create_dir_all(dir)?;
        fs::write(dir.join(ATTRIBUTES_FILE), &bytes)?;
        fs::write(dir.join(ATTRIBUTES_MANIFEST_FILE), manifest.render())?;
        Ok(AttributesSummary {
            doc_count,
            data_size,
            data_crc32: checksum,
        })
    }
}

/// Summary of written attribute columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttributesSummary {
    /// Number of rows written.
    pub doc_count: u32,
    /// Size of the data file in bytes.
    pub data_size: u64,
    /// CRC-32 of the data file content (everything before the footer).
    pub data_crc32: u32,
}

/// Metadata stored beside the attribute data file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AttributesManifest {
    /// Format version.
    format_version: u32,
    /// Number of rows.
    doc_count: u32,
    /// Size of the data file in bytes.
    data_size: u64,
    /// CRC-32 of the data file content.
    data_crc32: u32,
}

impl AttributesManifest {
    /// Renders the manifest as deterministic `key=value` text.
    fn render(&self) -> String {
        format!(
            "format={MANIFEST_FORMAT}\n\
             format_version={}\n\
             doc_count={}\n\
             data_file={ATTRIBUTES_FILE}\n\
             data_size={}\n\
             data_crc32=0x{:08x}\n\
             row_size={ROW_SIZE}\n",
            self.format_version, self.doc_count, self.data_size, self.data_crc32
        )
    }

    /// Parses manifest text produced by [`AttributesManifest::render`].
    ///
    /// # Errors
    ///
    /// Returns [`AttributesError::Manifest`] for a missing, duplicated or
    /// malformed key.
    fn parse(text: &str) -> Result<Self, AttributesError> {
        let mut fields = std::collections::BTreeMap::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(AttributesError::Manifest("line without '='"));
            };
            if fields.insert(key, value).is_some() {
                return Err(AttributesError::Manifest("duplicate manifest key"));
            }
        }
        if take_field(&mut fields, "format")? != MANIFEST_FORMAT {
            return Err(AttributesError::Manifest("unknown manifest format"));
        }
        if take_field(&mut fields, "data_file")? != ATTRIBUTES_FILE {
            return Err(AttributesError::Manifest("unexpected data file name"));
        }
        let manifest = Self {
            format_version: take_field(&mut fields, "format_version")?
                .parse()
                .map_err(|_| AttributesError::Manifest("invalid format version"))?,
            doc_count: take_field(&mut fields, "doc_count")?
                .parse()
                .map_err(|_| AttributesError::Manifest("invalid doc count"))?,
            data_size: take_field(&mut fields, "data_size")?
                .parse()
                .map_err(|_| AttributesError::Manifest("invalid data size"))?,
            data_crc32: parse_crc32(take_field(&mut fields, "data_crc32")?)?,
        };
        let row_size: usize = take_field(&mut fields, "row_size")?
            .parse()
            .map_err(|_| AttributesError::Manifest("invalid row size"))?;
        if row_size != ROW_SIZE {
            return Err(AttributesError::Manifest("unexpected row size"));
        }
        if !fields.is_empty() {
            return Err(AttributesError::Manifest("unknown manifest key"));
        }
        Ok(manifest)
    }
}

/// Removes `key` from parsed manifest fields.
fn take_field<'a>(
    fields: &mut std::collections::BTreeMap<&'a str, &'a str>,
    key: &str,
) -> Result<&'a str, AttributesError> {
    fields
        .remove(key)
        .ok_or(AttributesError::Manifest("missing manifest key"))
}

/// Parses a `0x`-prefixed CRC-32 value.
fn parse_crc32(value: &str) -> Result<u32, AttributesError> {
    let digits = value
        .strip_prefix("0x")
        .ok_or(AttributesError::Manifest("CRC-32 must be 0x-prefixed"))?;
    u32::from_str_radix(digits, 16).map_err(|_| AttributesError::Manifest("invalid CRC-32"))
}

/// Read-only attribute columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attributes {
    /// Number of documents.
    doc_count: u32,
    /// Decoded columns.
    columns: Columns,
}

impl Attributes {
    /// Opens the attribute files stored in directory `dir`.
    ///
    /// # Errors
    ///
    /// Returns [`AttributesError`] when the files are missing, malformed, fail
    /// their checksum, or disagree with the manifest.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, AttributesError> {
        let dir = dir.as_ref();
        let manifest =
            AttributesManifest::parse(&fs::read_to_string(dir.join(ATTRIBUTES_MANIFEST_FILE))?)?;
        let bytes = fs::read(dir.join(ATTRIBUTES_FILE))?;
        if u64::try_from(bytes.len()).ok() != Some(manifest.data_size) {
            return Err(AttributesError::Manifest("data size does not match"));
        }
        if bytes.len() < FOOTER_SIZE {
            return Err(AttributesError::Truncated);
        }
        let stored = u32::from_le_bytes(
            bytes[bytes.len() - FOOTER_SIZE..]
                .try_into()
                .map_err(|_| AttributesError::Truncated)?,
        );
        if stored != manifest.data_crc32 {
            return Err(AttributesError::ChecksumMismatch {
                expected: manifest.data_crc32,
                computed: stored,
            });
        }
        let attributes = Self::parse(&bytes)?;
        if attributes.doc_count != manifest.doc_count {
            return Err(AttributesError::Manifest("doc count does not match"));
        }
        Ok(attributes)
    }

    /// Parses and validates one attribute data file.
    fn parse(bytes: &[u8]) -> Result<Self, AttributesError> {
        if bytes.len() < HEADER_SIZE + FOOTER_SIZE {
            return Err(AttributesError::Truncated);
        }
        let magic: [u8; 4] = bytes[..4]
            .try_into()
            .map_err(|_| AttributesError::Truncated)?;
        if magic != ATTRIBUTES_MAGIC {
            return Err(AttributesError::BadMagic { found: magic });
        }
        let version = read_u32_at(bytes, 4)?;
        if version != ATTRIBUTES_FORMAT_VERSION {
            return Err(AttributesError::UnsupportedVersion {
                found: version,
                supported: ATTRIBUTES_FORMAT_VERSION,
            });
        }
        let doc_count = read_u32_at(bytes, 8)?;
        let rows = usize::try_from(doc_count)
            .map_err(|_| AttributesError::Corrupt("doc count does not fit usize"))?;
        let expected = rows
            .checked_mul(ROW_SIZE)
            .and_then(|size| size.checked_add(HEADER_SIZE + FOOTER_SIZE))
            .ok_or(AttributesError::Corrupt("file size overflow"))?;
        if bytes.len() < expected {
            return Err(AttributesError::Truncated);
        }
        if bytes.len() > expected {
            return Err(AttributesError::Corrupt("trailing bytes after footer"));
        }
        let stored = read_u32_at(bytes, expected - FOOTER_SIZE)?;
        let computed = crc32(&bytes[..expected - FOOTER_SIZE]);
        if stored != computed {
            return Err(AttributesError::ChecksumMismatch {
                expected: stored,
                computed,
            });
        }

        let mut cursor = &bytes[HEADER_SIZE..expected - FOOTER_SIZE];
        let columns = Columns {
            age_min_days: take_u32s(&mut cursor, rows)?,
            age_max_days: take_u32s(&mut cursor, rows)?,
            sex: take_u8s(&mut cursor, rows)?,
            status: take_u8s(&mut cursor, rows)?,
            phase: take_u16s(&mut cursor, rows)?,
            start_date_days: take_i32s(&mut cursor, rows)?,
            enrollment: take_u32s(&mut cursor, rows)?,
        };
        Ok(Self { doc_count, columns })
    }

    /// Number of documents covered.
    #[must_use]
    pub fn doc_count(&self) -> u32 {
        self.doc_count
    }

    /// Decoded attributes of `doc_id`, or `None` when it is out of range.
    #[must_use]
    pub fn row(&self, doc_id: u32) -> Option<AttributeRow> {
        let index = usize::try_from(doc_id).ok()?;
        if index >= usize::try_from(self.doc_count).ok()? {
            return None;
        }
        Some(AttributeRow {
            age_min_days: self
                .columns
                .age_min_days
                .get(index)
                .copied()
                .filter(|&value| value != AGE_ABSENT),
            age_max_days: self
                .columns
                .age_max_days
                .get(index)
                .copied()
                .filter(|&value| value != AGE_ABSENT),
            sex: *self.columns.sex.get(index)?,
            status: *self.columns.status.get(index)?,
            phase: *self.columns.phase.get(index)?,
            start_date_days: self
                .columns
                .start_date_days
                .get(index)
                .copied()
                .filter(|&value| value != 0),
            enrollment: self
                .columns
                .enrollment
                .get(index)
                .copied()
                .filter(|&value| value != 0),
        })
    }

    /// Minimum age in days of `doc_id`, `None` when absent or out of range.
    #[must_use]
    pub fn age_min_days(&self, doc_id: u32) -> Option<u32> {
        self.row(doc_id)?.age_min_days
    }

    /// Maximum age in days of `doc_id`, `None` when absent or out of range.
    #[must_use]
    pub fn age_max_days(&self, doc_id: u32) -> Option<u32> {
        self.row(doc_id)?.age_max_days
    }

    /// Sex code of `doc_id`, `None` when out of range.
    #[must_use]
    pub fn sex(&self, doc_id: u32) -> Option<u8> {
        Some(self.row(doc_id)?.sex)
    }

    /// Status code of `doc_id`, `None` when out of range.
    #[must_use]
    pub fn status(&self, doc_id: u32) -> Option<u8> {
        Some(self.row(doc_id)?.status)
    }

    /// Phase bitmask of `doc_id`, `None` when out of range.
    #[must_use]
    pub fn phase(&self, doc_id: u32) -> Option<u16> {
        Some(self.row(doc_id)?.phase)
    }

    /// Start date in days since the epoch, `None` when absent or out of range.
    #[must_use]
    pub fn start_date_days(&self, doc_id: u32) -> Option<i32> {
        self.row(doc_id)?.start_date_days
    }

    /// Enrollment of `doc_id`, `None` when absent or out of range.
    #[must_use]
    pub fn enrollment(&self, doc_id: u32) -> Option<u32> {
        self.row(doc_id)?.enrollment
    }
}

/// Reads a little-endian `u32` at `offset`.
fn read_u32_at(bytes: &[u8], offset: usize) -> Result<u32, AttributesError> {
    let chunk = bytes
        .get(offset..offset + 4)
        .ok_or(AttributesError::Truncated)?;
    Ok(u32::from_le_bytes(
        chunk.try_into().map_err(|_| AttributesError::Truncated)?,
    ))
}

/// Takes `count` little-endian `u32` values from the front of `input`.
fn take_u32s(input: &mut &[u8], count: usize) -> Result<Vec<u32>, AttributesError> {
    let bytes = take_bytes(input, count, 4)?;
    let (chunks, _) = bytes.as_chunks::<4>();
    Ok(chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect())
}

/// Takes `count` little-endian `i32` values from the front of `input`.
fn take_i32s(input: &mut &[u8], count: usize) -> Result<Vec<i32>, AttributesError> {
    let bytes = take_bytes(input, count, 4)?;
    let (chunks, _) = bytes.as_chunks::<4>();
    Ok(chunks
        .iter()
        .map(|chunk| i32::from_le_bytes(*chunk))
        .collect())
}

/// Takes `count` little-endian `u16` values from the front of `input`.
fn take_u16s(input: &mut &[u8], count: usize) -> Result<Vec<u16>, AttributesError> {
    let bytes = take_bytes(input, count, 2)?;
    let (chunks, _) = bytes.as_chunks::<2>();
    Ok(chunks
        .iter()
        .map(|chunk| u16::from_le_bytes(*chunk))
        .collect())
}

/// Takes `count` raw bytes from the front of `input`.
fn take_u8s(input: &mut &[u8], count: usize) -> Result<Vec<u8>, AttributesError> {
    Ok(take_bytes(input, count, 1)?.to_vec())
}

/// Splits the first `count * width` bytes off `input`.
fn take_bytes<'a>(
    input: &mut &'a [u8],
    count: usize,
    width: usize,
) -> Result<&'a [u8], AttributesError> {
    let total = count
        .checked_mul(width)
        .ok_or(AttributesError::Corrupt("column size overflow"))?;
    if input.len() < total {
        return Err(AttributesError::Truncated);
    }
    let (head, rest) = input.split_at(total);
    *input = rest;
    Ok(head)
}

/// Errors returned when writing or reading attribute columns.
#[derive(Debug)]
pub enum AttributesError {
    /// An underlying filesystem operation failed.
    Io(io::Error),
    /// The data file does not start with [`ATTRIBUTES_MAGIC`].
    BadMagic {
        /// The four bytes that were found instead.
        found: [u8; 4],
    },
    /// The file declares a format version this build does not understand.
    UnsupportedVersion {
        /// The version found in the file.
        found: u32,
        /// The version this build supports ([`ATTRIBUTES_FORMAT_VERSION`]).
        supported: u32,
    },
    /// The file ends before a fixed-size structure or column is complete.
    Truncated,
    /// A structural invariant of the layout does not hold.
    Corrupt(&'static str),
    /// The stored checksum does not match the content.
    ChecksumMismatch {
        /// The checksum stored in the footer.
        expected: u32,
        /// The checksum computed over the content.
        computed: u32,
    },
    /// The manifest is missing or malformed.
    Manifest(&'static str),
}

impl fmt::Display for AttributesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "I/O error: {error}"),
            Self::BadMagic { found } => write!(
                formatter,
                "bad attributes magic {found:?}, expected {ATTRIBUTES_MAGIC:?}"
            ),
            Self::UnsupportedVersion { found, supported } => write!(
                formatter,
                "unsupported attributes format version {found}, this build supports {supported}"
            ),
            Self::Truncated => formatter.write_str("attributes file is truncated"),
            Self::Corrupt(reason) => write!(formatter, "corrupt attributes: {reason}"),
            Self::ChecksumMismatch { expected, computed } => write!(
                formatter,
                "attributes checksum mismatch: stored {expected:#010x}, computed {computed:#010x}"
            ),
            Self::Manifest(reason) => write!(formatter, "corrupt attributes manifest: {reason}"),
        }
    }
}

impl std::error::Error for AttributesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for AttributesError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        AGE_ABSENT, AttributeRow, Attributes, AttributesBuilder, PHASE_1, PHASE_2, PHASE_3,
        PHASE_NA, PHASE_NONE, SEX_ALL, SEX_FEMALE, SEX_MALE, SEX_UNKNOWN, STATUS_COMPLETED,
        STATUS_RECRUITING, STATUS_SUSPENDED, STATUS_UNKNOWN, days_since_epoch,
    };

    /// Deterministic LCG (MMIX constants), the generator the other fuzz loops
    /// in this workspace use.
    struct Lcg(u64);

    impl Lcg {
        const fn new(seed: u64) -> Self {
            Self(seed)
        }

        fn next_u32(&mut self) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(self.0 >> 32).expect("upper half fits u32")
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next_u32()).expect("u32 fits usize") % bound
        }
    }

    #[test]
    fn days_since_epoch_handles_partial_and_full_dates() {
        assert_eq!(days_since_epoch("1970-01-01"), Some(0));
        assert_eq!(days_since_epoch("1970"), Some(0));
        assert_eq!(days_since_epoch("2020"), Some(18_262));
        assert_eq!(days_since_epoch("2020-02"), Some(18_293));
        assert_eq!(days_since_epoch("2020-03-15"), Some(18_336));
        assert_eq!(days_since_epoch("2000-02-29"), Some(11_016));
        assert_eq!(days_since_epoch("2020-02-29"), Some(18_321));
    }

    #[test]
    fn days_since_epoch_rejects_malformed_dates() {
        for date in [
            "",
            "20",
            "2020-13-01",
            "2020-00-01",
            "2020-02-30",
            "2020-1-1-1",
            "x-y-z",
        ] {
            assert_eq!(days_since_epoch(date), None, "date {date:?}");
        }
    }

    #[test]
    fn attribute_rows_decode_registry_values() {
        let row = AttributeRow::from_record(&json!({
            "min_age": 3650,
            "max_age": null,
            "sex": "FEMALE",
            "status": "recruiting",
            "phase": "PHASE2, PHASE3",
            "start_date": "2020-03-15",
            "enrollment": 120,
        }));
        assert_eq!(row.age_min_days, Some(3650));
        assert_eq!(row.age_max_days, None);
        assert_eq!(row.sex, SEX_FEMALE);
        assert_eq!(row.status, STATUS_RECRUITING);
        assert_eq!(row.phase, PHASE_2 | PHASE_3);
        assert_eq!(row.start_date_days, Some(18_336));
        assert_eq!(row.enrollment, Some(120));

        let empty = AttributeRow::from_record(&json!({}));
        assert_eq!(empty.age_min_days, None);
        assert_eq!(empty.age_max_days, None);
        assert_eq!(empty.sex, SEX_UNKNOWN);
        assert_eq!(empty.status, STATUS_UNKNOWN);
        assert_eq!(empty.phase, PHASE_NONE);
        assert_eq!(empty.start_date_days, None);
        assert_eq!(empty.enrollment, None);
    }

    #[test]
    fn attribute_rows_map_all_sex_and_phase_variants() {
        let all = AttributeRow::from_record(&json!({
            "sex": "ALL",
            "status": "COMPLETED",
            "phase": "EARLY_PHASE1,PHASE1,NA",
            "min_age": 0,
            "max_age": 40_000,
        }));
        assert_eq!(all.sex, SEX_ALL);
        assert_eq!(all.status, STATUS_COMPLETED);
        assert_eq!(all.phase, super::PHASE_EARLY_1 | PHASE_1 | PHASE_NA);
        assert_eq!(all.age_min_days, Some(0));
        assert_eq!(all.age_max_days, Some(40_000));
        assert_ne!(all.age_min_days, Some(AGE_ABSENT));
    }

    #[test]
    fn random_rows_round_trip_with_sentinels() {
        const SEXES: [(&str, u8); 4] = [
            ("FEMALE", SEX_FEMALE),
            ("MALE", SEX_MALE),
            ("ALL", SEX_ALL),
            ("OTHER", SEX_UNKNOWN),
        ];
        const STATUSES: [(&str, u8); 4] = [
            ("RECRUITING", STATUS_RECRUITING),
            ("COMPLETED", STATUS_COMPLETED),
            ("SUSPENDED", STATUS_SUSPENDED),
            ("BOGUS", STATUS_UNKNOWN),
        ];
        const PHASES: [(&str, u16); 4] = [
            ("PHASE1,PHASE2", PHASE_1 | PHASE_2),
            ("PHASE3", PHASE_3),
            ("EARLY_PHASE1,NA", super::PHASE_EARLY_1 | PHASE_NA),
            ("", PHASE_NONE),
        ];

        let mut rng = Lcg::new(0x5EED_0BAD_2026);
        let dir = std::env::temp_dir().join(format!(
            "browspriv-attributes-roundtrip-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mut builder = AttributesBuilder::new();
        let mut expected = Vec::new();
        for _ in 0..500 {
            // Every fifth row omits the age; every fifth stores the u32::MAX
            // sentinel, which must decode as absent.
            let age_min = match rng.below(5) {
                0 => None,
                1 => Some(AGE_ABSENT),
                _ => Some(u32::try_from(rng.below(40_000)).expect("fits u32") + 1),
            };
            let age_max = match rng.below(5) {
                0 => None,
                1 => Some(AGE_ABSENT),
                _ => Some(u32::try_from(rng.below(60_000)).expect("fits u32") + 1),
            };
            let (sex_text, sex_code) = SEXES[rng.below(SEXES.len())];
            let (status_text, status_code) = STATUSES[rng.below(STATUSES.len())];
            let (phase_text, phase_code) = PHASES[rng.below(PHASES.len())];
            // 1970-01-01 is day 0, reserved for "absent" in v1: it is stored
            // but decodes as None.
            let start_date: Option<String> = match rng.below(4) {
                0 => None,
                1 => Some("1970-01-01".to_owned()),
                _ => Some(format!(
                    "{}-{:02}-{:02}",
                    1970 + rng.below(130),
                    1 + rng.below(12),
                    1 + rng.below(28)
                )),
            };
            let enrollment = match rng.below(4) {
                0 => None,
                1 => Some(0),
                _ => Some(u32::try_from(rng.below(10_000)).expect("fits u32") + 1),
            };

            builder.push(&json!({
                "min_age": age_min,
                "max_age": age_max,
                "sex": sex_text,
                "status": status_text,
                "phase": phase_text,
                "start_date": start_date,
                "enrollment": enrollment,
            }));
            expected.push(AttributeRow {
                age_min_days: age_min.filter(|&value| value != AGE_ABSENT),
                age_max_days: age_max.filter(|&value| value != AGE_ABSENT),
                sex: sex_code,
                status: status_code,
                phase: phase_code,
                start_date_days: start_date
                    .as_deref()
                    .and_then(days_since_epoch)
                    .filter(|&days| days != 0),
                enrollment: enrollment.filter(|&value| value != 0),
            });
        }

        builder.finish(&dir).expect("write attribute columns");
        let attributes = Attributes::open(&dir).expect("open attribute columns");
        assert_eq!(attributes.doc_count(), 500);
        for (doc_id, expected) in expected.iter().enumerate() {
            let doc_id = u32::try_from(doc_id).expect("fits u32");
            assert_eq!(
                &attributes.row(doc_id).expect("row"),
                expected,
                "row {doc_id}"
            );
        }
        assert_eq!(attributes.row(500), None, "out-of-range rows are absent");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

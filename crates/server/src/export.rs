//! CSV and TREC renderings of a search result list.
//!
//! Both formats are lossless over the fields the JSON response already
//! carries and are read back by the Python evaluation helpers
//! (`python/eval/io.py` for TREC runs; the CSV is RFC 4180 with a header row).
//! Exported scores are the final ranking scores (BM25F, or reranker scores
//! when the request enabled reranking).

use std::fmt::Write as _;

use crate::search::SearchResult;

/// Query id written into TREC lines.
///
/// One search request is one query and the API has no query-id parameter, so
/// a fixed id keeps the run file well formed: `python/eval/io.py` groups by
/// it and the caller renames it when the run is joined with qrels.
pub const TREC_QID: &str = "q";

/// Name written in the TREC tag column.
pub const TREC_TAG: &str = "browspriv";

/// Renders `results` as CSV with a header row.
///
/// Columns: `nct_id,title,status,phase,score,snippet`. Fields containing a
/// comma, quote or newline are quoted and inner quotes doubled (RFC 4180);
/// absent status and phase are empty fields.
#[must_use]
pub fn csv(results: &[SearchResult]) -> String {
    let mut out = String::from("nct_id,title,status,phase,score,snippet\n");
    for result in results {
        let fields = [
            result.nct_id.clone(),
            result.title.clone(),
            result.status.clone().unwrap_or_default(),
            result.phase.clone().unwrap_or_default(),
            format!("{:.6}", result.score),
            result.snippet.clone(),
        ];
        for (position, field) in fields.iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            out.push_str(&quote(field));
        }
        out.push('\n');
    }
    out
}

/// Quotes one CSV field when it contains a delimiter, quote or line break.
fn quote(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// Renders `results` as TREC run lines: `qid Q0 nct_id rank score tag`.
///
/// Ranks are 1-based positions in `results`, scores are printed with six
/// decimals, and `qid` is [`TREC_QID`]. `python/eval/io.py`'s
/// `load_trec_run` reads the file back as `{qid: {nct_id: score}}`.
#[must_use]
pub fn trec(results: &[SearchResult], qid: &str) -> String {
    let mut out = String::new();
    for (position, result) in results.iter().enumerate() {
        let _ = writeln!(
            out,
            "{qid} Q0 {} {} {:.6} {TREC_TAG}",
            result.nct_id,
            position + 1,
            result.score
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{csv, trec};
    use crate::search::{Explanation, SearchResult};

    fn result(id: &str, title: &str, snippet: &str, score: f32) -> SearchResult {
        SearchResult {
            nct_id: id.to_owned(),
            title: title.to_owned(),
            status: Some("RECRUITING".to_owned()),
            phase: None,
            conditions: Vec::new(),
            snippet: snippet.to_owned(),
            brief: None,
            score,
            distance_km: None,
            explanation: Explanation::default(),
        }
    }

    #[test]
    fn csv_has_a_header_and_quotes_special_fields() {
        let results = [
            result("NCT00000001", "Breast, cancer", "a <mark>b</mark>", 1.5),
            result("NCT00000002", "Plain", "quote \" here", 2.25),
        ];
        let text = csv(&results);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "nct_id,title,status,phase,score,snippet");
        assert_eq!(
            lines[1],
            "NCT00000001,\"Breast, cancer\",RECRUITING,,1.500000,a <mark>b</mark>"
        );
        assert_eq!(
            lines[2],
            "NCT00000002,Plain,RECRUITING,,2.250000,\"quote \"\" here\""
        );
    }

    #[test]
    fn trec_lines_have_the_run_shape() {
        let results = [
            result("NCT00000001", "first", "", 2.5),
            result("NCT00000002", "second", "", 1.25),
        ];
        let text = trec(&results, "q");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        let parts: Vec<&str> = lines[0].split_whitespace().collect();
        assert_eq!(parts.len(), 6, "qid Q0 docid rank score tag");
        assert_eq!(parts[0], "q");
        assert_eq!(parts[1], "Q0");
        assert_eq!(parts[2], "NCT00000001");
        assert_eq!(parts[3], "1");
        assert_eq!(parts[4], "2.500000");
        assert_eq!(parts[5], "browspriv");
        assert_eq!(lines[1].split_whitespace().nth(3), Some("2"));
    }
}

# ADR 014: Explanation method

- Status: Accepted (CP13, CP17, CP18)
- Related: PRD v1.1 section 7.7, `docs/logs/CP13.md`, `docs/logs/CP17.md`,
  `docs/logs/CP8.md`, `docs/logs/CP10.md`, `crates/eligibility/src/explanation.rs`,
  `crates/server/src/{search,matching,ranking}.rs`

## Context

PRD 7.7 requires the API to explain every result: for ranking, per query term and per
field BM25F contributions, expansion terms and their weights, status/recency
contributions, reranker score and top features, and a score waterfall; for match mode,
each criterion with its type, parse confidence, evaluation result and the profile
field used, with unknown criteria in their own group; plus provenance (snapshot date,
index version, NCT ID, last update) and a visible limits note. Explanations must be
useful without leaking profile text (ADR 018) and must not make the query path
prohibitively expensive.

## Decision

- **Ranking explanation is structured, per entry, and additive.** Each search hit
  carries entries `{term, field, idf, tf, contribution}` for every (term, field)
  scored; a document's entries sum to its score (a test asserts the sum within `1e-4`).
  Phrase entries carry the phrase count and the best matched field; expanded terms
  carry their `weight` (ADR 005). At the v1 server this is per term/field, with one
  `idf` per term from the unfiltered document frequency.
- **The waterfall is the entry list itself**, not a separate artifact: the sorted
  entries and their contributions *are* the score decomposition. There is no chart
  component in the web UI that draws it.
- **Eligibility explanation is per criterion, rendered as a stable line**:
  `#<id> [<Kind>] <Result> (confidence <0.00>, profile field <field>): <reason>`.
  Unknown criteria are repeated in their own group by kind, and the verdict line uses
  the uncertainty wording (ADR 012). The web card parses exactly this format and keeps
  unparseable lines verbatim.
- **Provenance is exposed where it is cheap and true**: snapshot date and index version
  from `GET /api/v1/stats`; NCT ID and registry fields (including last update date) in
  trial detail; the safety statement in every JSON response.
- **Snippets** are best-window, at most 200 source characters around the densest match
  cluster, HTML-escaped before `<mark>` tags are inserted, drawn from the
  highest-priority matched field.
- **Explanations are built only for documents the bounded top-k heap accepts**, not for
  every match - a measured performance decision from the load-test work.

## Alternatives

- **Opaque score only** (rejected by the PRD and by trust requirements).
- **SHAP or model-agnostic attributions** (not applicable): the score is an explicit
  BM25F sum, so the exact additive decomposition is available.
- **Generated natural-language explanations** (rejected): no generative model is in scope, and templates over structured entries are safer for medical wording.
- **Explaining every matching document** (rejected): measured as the dominant cost (22.1 ms of a 41 ms cold request for 94.6k entries, `docs/benchmarks/loadtest.md`).
- **Logging explanations** (rejected): profile/query text never reaches logs (ADR 018).

## Consequences

- The explanation is exact for what is scored, but not complete against PRD 7.7: no
  status/recency contribution (not scored), no reranker score or feature list in the
  serving path (the reranker is an offline evaluation tool), and no provenance block
  inside each search hit (it lives in stats/trial detail).
- A phrase contribution is not a per-term BM25 sum, so a phrase-only query's entry is
  the whole score; this is documented rather than disguised.
- Explanation cost is bounded by top-k, which keeps the cold-path p95 target met after
  the pruning work.
- The web layer parses rendered strings, so the line format is a de facto API contract;
  changing it breaks the card.

# ADR 003: Tokenization, stopwords and stemming

- Status: Accepted (2026-12-06, measured on the BEIR test split)
- Related: PRD v1.1 section 7.2, `docs/benchmarks/ours-vs-lucene.md`, ADR 001

## Context

The engine tokenizer (`crates/engine/src/tokenizer.rs`) lowercases, splits on
non-alphanumerics with biomedical joining rules, and does **no stemming and no
stopword removal**. The Lucene/Anserini baseline in
`docs/benchmarks/ours-vs-lucene.md` uses `DefaultEnglishAnalyzer`: the standard
tokenizer plus English stopwords plus Porter stemming. At k1=0.9 b=0.4 the
measured gap was nfcorpus 0.3218 vs 0.2924 nDCG@10 and scifact 0.6789 vs 0.6429.

PRD 7.2 asks for stemming as a switch compared on judged data, and for
stopwords on by default with medical exceptions because negation matters in
eligibility text. This ADR records the ablation that decides both, and the
resulting project default.

## Decision

- Analysis is a post-tokenization stage:
  `AnalyzerConfig { stopwords: bool, stemming: Stemmer }` with
  `Stemmer::{None, Light, Porter}`, applied by
  `tokenize_with(input, &config)`. Token byte offsets are preserved, so
  snippet highlighting keeps working.
- **Stopword list**: the 33-word English set from Lucene's `EnglishAnalyzer`
  (`ENGLISH_STOPWORDS`).
- **Medical exceptions** are never removed: `no`, `non`, `none`, `not`,
  `plus`, `without` (`MEDICAL_EXCEPTIONS`). Negation decides whether an
  eligibility criterion applies, and `non`/`plus` are productive medical
  prefixes and joiners (`non-small`, `CD4+`).
- **Stemmers**: `Light` is conservative plural/verb-`s` stripping
  (`trials` -> `trial`, `ponies` -> `pony`, `class`/`status`/`analysis`
  unchanged). `Porter` is the full Porter (1980) algorithm in std-only Rust,
  unit-tested against the paper's reference examples.
- **Project default for retrieval: Porter stemming, stopwords off**
  (`stopwords: false, stemming: Porter`). Measurement-driven: Porter alone
  has the best nDCG@10 and MRR@10 on both judged collections, and adding
  stopwords does not improve either metric (see below).
- `beir_eval --analysis` accepts
  `none|stop|light|porter|stop+light|stop+porter` and **defaults to `none`**,
  so every previously published run file stays reproducible. The `none` run
  is byte-identical to the pre-ablation baseline runs.

This deviates from PRD 7.2's provisional "stopwords default on": the
ablation shows no retrieval gain from removing them, while the list (with its
medical exceptions) remains available for consumers that want it. The
eligibility parser never relied on stopword removal for negation.

## Measured ablation

8 runs, k1=0.9 b=0.4, `--hits 1000`, same corpora/qrels/text assembly as
`ours-vs-lucene.md` (323 judged nfcorpus queries, 300 scifact):

| Collection | Analysis | nDCG@10 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| nfcorpus | none | 0.2924 | 0.4990 | 0.2239 |
| nfcorpus | stop | 0.2944 | 0.4984 | 0.2238 |
| nfcorpus | porter | **0.3091** | **0.5098** | 0.2338 |
| nfcorpus | stop+porter | 0.3091 | 0.5078 | **0.2341** |
| scifact | none | 0.6429 | 0.6077 | 0.8626 |
| scifact | stop | 0.6442 | 0.6075 | 0.8626 |
| scifact | porter | **0.6701** | **0.6349** | 0.8969 |
| scifact | stop+porter | 0.6674 | 0.6321 | **0.8976** |
| nfcorpus | Lucene Anserini | **0.3218** | - | - |
| scifact | Lucene Anserini | **0.6789** | - | - |

Unrounded nDCG@10, nfcorpus: porter 0.309144, stop+porter 0.309088 - Porter
leads by 0.00006, so the bold row is not a tie. `stop+porter` wins only
recall@100, by 0.0003 (nfcorpus) and 0.0007 (scifact), while losing MRR@10 on
both.

Remaining gap with the best config (porter):

| Collection | Lucene | Ours | Delta | Relative | Gap before | Share closed |
| --- | --- | --- | --- | --- | --- | --- |
| nfcorpus | 0.3218 | 0.3091 | -0.0127 | -3.9% | -0.0294 | 57% |
| scifact | 0.6789 | 0.6701 | -0.0088 | -1.3% | -0.0360 | 76% |

Stemming explains most of the scifact gap and about half of the nfcorpus
gap. The remaining difference is not in this matrix: the tokenizers still
differ (Lucene's `StandardTokenizer` splits hyphenated compounds and units
that our biomedical tokenizer keeps joined, e.g. `her2-positive`), Lucene
drops `no`/`not` while we keep them, and document-length normalization
counts different tokens.

## Alternatives

- **none** (rejected): worst nDCG@10 and MRR@10 on both collections.
- **stop only** (rejected): +0.0020 nDCG@10 on nfcorpus and +0.0013 on
  scifact, an order of magnitude less than Porter, and MRR@10 drops slightly.
- **stop+porter** (rejected): loses to Porter alone on nDCG@10 (both
  collections, by 0.00006 and 0.0028) and on MRR@10 (by 0.0021 and 0.0028).
- **light** (implemented, `--analysis light`, not part of the measured
  matrix): a conservative s-stripper that does not conflate
  `treatment`/`treat`, so it is expected to recover less than Porter. It
  stays available but is not the default.
- **Stem each hyphen segment separately** (follow-up): the Porter stemmer
  runs on the whole token, so `her2-positive` stems to `her2-posit` while a
  standalone `positive` stems to `posit`; splitting compounds first would
  make them agree.

## Consequences

- Retrieval defaults to Porter stemming with stopwords kept; the eval
  harness defaults to `none`, and every run file must record `--analysis`
  to be comparable.
- Porter is aggressive on biomedical identifiers only through ASCII
  suffixes; Greek letters, CJK and identifiers like `cd4+` pass through
  unchanged (unit-tested).
- The stopword list is fixed English; if it is extended, the medical
  exceptions must stay excluded and the ablation re-run before changing the
  default.
- The remaining gap to Lucene (3.9% nfcorpus, 1.3% scifact relative) is
  attributable to tokenizer differences, the stopword list and length
  normalization, not to k1/b tuning or to the presence of stemming.

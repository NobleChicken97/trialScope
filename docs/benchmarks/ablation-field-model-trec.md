# Ablation: does the field model explain the TREC CT 2021 gap?

Date: 2026-12-11. Collection: TREC Clinical Trials 2021 (375,580 trials,
75 patient queries, 35,832 judgments). Evaluator: `beir_eval` + `eval.cli`.
Parameters: Porter, stopwords kept, k1 = 1.2, b = 0.75, top-1000.

## Question

At equal query weighting, our plain concatenated BM25 scored 0.3342 nDCG@10
against Lucene's 0.3644, a gap of -0.0302 (permutation p = 0.0278). Anserini
indexes `title + ". " + text` as one field; our server can score several
fields with BM25F weights. Does the field model explain the remaining gap?

Short answer: **the field model is worth +0.0264 nDCG@10 at the shipped query
policy and is large enough to explain most of the gap, but the decisive
equal-weighting BM25F run could not be produced with the surviving tooling.**
It is now the leading hypothesis, not a proven explanation. Stopwords, by
contrast, are ruled out ([ablation-stopwords-trec.md](ablation-stopwords-trec.md)).

## Which path produced 0.3342

The 0.3342 run is the **plain concatenated path**, not the BM25F path:

1. `beir_eval` builds it with `build_index(..., fields = false)`: it joins
   `title + ". " + text` and calls `InMemoryIndex::add_document`, one field
   (`crates/tools/src/bin/beir_eval.rs`, `build_index`). The `--bm25f` flag
   takes the other branch (`add_document_fields`) and tags its run lines
   `bm25f`; the archived `target/bench/runs/trec-ct-2021-porter.run` is tagged
   `bm25` on all 75,000 lines, and `docs/logs/CP-PARITY.md` records it as the
   pre-fix evaluator run.
2. Analysis is Porter with stopwords kept, k1 = 1.2, b = 0.75, top-1000.
3. Query weighting was **per occurrence**, the pre-2026-12-09 evaluator
   policy. The current `distinct_terms` keeps the first occurrence of every
   analyzed term and there is no flag to restore the old behaviour. The
   pre-change build artifact still on disk
   (`target/release/build/browspriv-tools/72c64c03dde0fbac/out/beir_eval`,
   2026-12-09 12:01) already deduplicates: a one-document probe with query
   `alpha alpha` scores `idf x 1 = 0.287682`, not `idf x 1.375 = 0.395563`.

Consequence: the archived run is the only per-occurrence measurement, and
BM25F at equal query weighting **cannot be measured** with the available
binaries. This ablation therefore measures the field model at the shipped
(deduplicated) query policy and keeps the archived per-occurrence plain run
for the established equal-weighting comparison. The missing 2x2 cell is
called out below.

Terminology note: `beir_eval`'s BM25F is **two fields** (title id 0, body id
1), not eight. The server's 8-field enum with its BEIR preset
`[2.0, 0.0, 1.0, 0, 0, 0, 0, 0]` has exactly two non-zero weights
(`BriefTitle` 2.0, `Summary` 1.0), so `--title-weight 2 --body-weight 1` is
the offline equivalent of that preset. It is not the server's default 8-field
weighting (both title fields 2.0, `EligibilityText` 1.5, the rest 1.0), which
the BEIR evaluator cannot construct from `title` / `text`: the BEIR `text` is
already a fixed-order concatenation of `summary`, `detailed_description`,
`eligibility` and `conditions` (`scripts/trec_to_beir.py`), so the original
field boundaries are lost.

## Configurations

| Label | Index | Query weighting | k1 / b | Analysis | Run |
| --- | --- | --- | --- | --- | --- |
| Plain, shipped | one field, `title + ". " + text` | deduplicated (shipped) | 1.2 / 0.75 | Porter, stopwords kept | `target/bench/runs/trec-abl-field-plain-dedup.run` |
| BM25F, title 2 / body 1 | two fields, separate per-field length norms | deduplicated (shipped) | 1.2 / 0.75 | Porter, stopwords kept | `target/bench/runs/trec-abl-field-bm25f-t2-b1-dedup.run` |
| Plain, per occurrence (archived) | one field, `title + ". " + text` | one score per occurrence | 1.2 / 0.75 | Porter, stopwords kept | `target/bench/runs/trec-ct-2021-porter.run` |
| Lucene BM25 | one field, `title + ". " + text` | qtf boost (`BoostQuery(term, count)`) | 1.2 / 0.75 | `DefaultEnglishAnalyzer` (Porter + English stopwords) | `data/lucene/runs/trec-ct-2021-bm25-k1.2-b0.75.run.tsv` |

The plain shipped run is byte-identical to the run already in
`docs/benchmarks/trec-collections.md` (md5
`af823fafded40397eab5cbe911ebd77f`, also matching `trec-abl-porter.run`), so
the baseline is deterministic and not a fresh source of variance.

## Results

| System | nDCG@10 | nDCG@100 | MRR@10 | recall@100 |
| --- | --- | --- | --- | --- |
| BM25F, title 2 / body 1, dedup | **0.4613** | **0.3473** | 0.7896 | **0.2587** |
| Plain, dedup (shipped) | 0.4349 | 0.2990 | **0.8063** | 0.2100 |
| Plain, per occurrence (archived) | 0.3342 | 0.2399 | 0.6888 | 0.1713 |
| Lucene BM25, qtf | 0.3644 | 0.2530 | 0.6953 | 0.1783 |

Both current-engine runs are 75 queries x top-1000, 0 queries with no hits.
Paired bootstrap over the 75 queries, 10,000 resamples, seed 42; p is the
sign-flip permutation test.

### Field model at the shipped policy (BM25F vs plain)

| Metric | BM25F (95% CI) | Plain (95% CI) | Delta (BM25F - plain) [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.4613 [0.410, 0.513] | 0.4349 [0.384, 0.489] | **+0.0264 [+0.004, +0.050]** (p=0.0242) | 0.0271 | 0.26 |
| ndcg@100 | 0.3473 [0.311, 0.385] | 0.2990 [0.267, 0.332] | **+0.0483 [+0.033, +0.064]** (p<0.001) | <0.001 | 0.70 |
| mrr@10 | 0.7896 [0.716, 0.859] | 0.8063 [0.737, 0.871] | -0.0168 [-0.063, +0.028] (p=0.476) | 0.487 | -0.08 |
| recall@100 | 0.2587 [0.224, 0.296] | 0.2100 [0.183, 0.239] | **+0.0487 [+0.033, +0.066]** (p<0.001) | <0.001 | 0.68 |

Per query, BM25F improves nDCG@10 on 45, worsens it on 29, one tie; nDCG@100
improves on 58 and worsens on 17. Field weighting lifts the deep ranking
much more than the top of the list: nDCG@100 and recall@100 are the large,
robust effects, nDCG@10 is nominal, and MRR is flat.

Holm-Bonferroni across the four metrics: nDCG@10's adjusted p is **0.054**,
just above 0.05, so it does not survive a strict family-wise correction;
nDCG@100 and recall@100 have adjusted p at 0.004 or below and do. The
nDCG@10 gain is therefore suggestive, not a corrected-significant result.

### BM25F vs Lucene at the same k1/b

| Metric | BM25F (95% CI) | Lucene (95% CI) | Delta (BM25F - Lucene) [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.4613 [0.410, 0.513] | 0.3644 [0.308, 0.421] | **+0.0969 [+0.052, +0.144]** (p<0.001) | <0.001 | 0.48 |
| ndcg@100 | 0.3473 [0.311, 0.385] | 0.2530 [0.215, 0.290] | **+0.0942 [+0.064, +0.127]** (p<0.001) | <0.001 | 0.66 |
| mrr@10 | 0.7896 [0.716, 0.859] | 0.6953 [0.609, 0.779] | **+0.0943 [+0.020, +0.173]** (p=0.0134) | 0.0186 | 0.28 |
| recall@100 | 0.2587 [0.224, 0.296] | 0.1783 [0.148, 0.210] | **+0.0804 [+0.053, +0.111]** (p<0.001) | <0.001 | 0.62 |

This comparison is not like-for-like on the query side: ours deduplicates,
Lucene applies its default qtf boost. Holm-Bonferroni across the four
metrics leaves the largest adjusted p at 0.0186 (MRR@10) and the other three
at 0.004 or below, so the win is not an artefact of the four-metric family.

### Shipped policy vs Lucene

Ours deduplicates and Lucene applies qtf, so this is the product's shipped
configuration against the baseline as configured, not engine parity. It
reproduces the table in `docs/benchmarks/trec-collections.md`.

| Metric | Plain, dedup (95% CI) | Lucene (95% CI) | Delta [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.4349 [0.384, 0.489] | 0.3644 [0.308, 0.421] | **+0.0706 [+0.027, +0.115]** (p=0.0014) | 0.0024 | 0.36 |
| ndcg@100 | 0.2990 [0.267, 0.332] | 0.2530 [0.215, 0.290] | **+0.0459 [+0.021, +0.073]** (p<0.001) | <0.001 | 0.39 |
| mrr@10 | 0.8063 [0.737, 0.871] | 0.6953 [0.609, 0.779] | **+0.1110 [+0.025, +0.200]** (p=0.0096) | 0.0163 | 0.28 |
| recall@100 | 0.2100 [0.183, 0.239] | 0.1783 [0.148, 0.210] | **+0.0317 [+0.011, +0.053]** (p=0.0014) | 0.0055 | 0.33 |

All four survive Holm-Bonferroni (largest adjusted p 0.0163). Per query:
ours better on 47, Lucene on 24, 4 ties.

### The equal-weighting baseline, re-verified

| Metric | Plain, per occurrence (95% CI) | Lucene (95% CI) | Delta [95% CI] | p permutation | d_z |
| --- | --- | --- | --- | --- | --- |
| ndcg@10 | 0.3342 [0.278, 0.392] | 0.3644 [0.308, 0.421] | **-0.0302 [-0.058, -0.004]** (p=0.0236) | 0.0278 | -0.25 |
| ndcg@100 | 0.2399 [0.201, 0.278] | 0.2530 [0.215, 0.290] | **-0.0131 [-0.022, -0.004]** (p=0.005) | 0.0057 | -0.32 |
| mrr@10 | 0.6888 [0.601, 0.774] | 0.6953 [0.609, 0.779] | -0.0065 [-0.067, +0.052] (p=0.832) | 0.834 | -0.02 |
| recall@100 | 0.1713 [0.141, 0.203] | 0.1783 [0.148, 0.210] | -0.0070 [-0.017, +0.002] (p=0.137) | 0.156 | -0.17 |

Per query: ours better on 30, Lucene on 36, 9 ties. This reproduces the
number in `docs/benchmarks/trec-collections.md` exactly; it is the gap the
ablation is trying to explain.

## Does the field model explain the gap?

At the shipped policy the field model is a real gain: **+0.0264 nDCG@10**,
which is 87% of the 0.0302 gap, and +0.048 on both nDCG@100 and recall@100.
It is the first structural difference, after stopwords were ruled out, that
is large enough to account for the gap.

The decisive cell, BM25F at per-occurrence query weighting, is **not
measured**: no surviving binary can restore the old evaluator, and
`beir_eval` has no flag for it. If the field effect transferred additively,
BM25F at equal weighting would be about 0.3342 + 0.0264 = 0.3606, roughly
0.004 behind Lucene instead of 0.030 behind. The per-query field delta and
per-query qtf delta are only weakly correlated (r = 0.15), which is
consistent with the two effects being roughly independent, but an additive
transfer of nDCG deltas is an extrapolation, not a measurement.

Verdict: **the field model is not ruled out and is the leading explanation;
it plausibly accounts for most of the equal-weighting gap, but it is not yet
proven to explain it.** The claim to put in a report today is "field
weighting is worth +0.026 nDCG@10 at the shipped policy and is large enough
to explain the remaining engine gap", not "the field model explains the gap".

## What to try next

1. **Measure the missing cell.** Add an evaluation-only query-weighting flag
   to `beir_eval` (`distinct` (default) / `occurrences`) and rerun BM25F with
   `occurrences`. The scorer already supports it (`Bm25f::search` scores a
   repeated term once per occurrence); only `distinct_terms` stands in the
   way. That single run decides whether the field model closes the -0.0302
   gap at equal weighting.
2. **Decompose the +0.0264.** Run BM25F with `--title-weight 1
   --body-weight 1` to separate the per-field length normalisation from the
   2x title boost. If the gain comes from the title weight alone, the next
   question is whether 2.0 is the right weight for clinical-trial titles;
   if it comes from the field split, the server's 8-field default deserves
   the same test.
3. **If BM25F at equal weighting does not close the gap, move to
   tokenization parity.** Lucene's `StandardTokenizer` splits hyphenated
   compounds and units that our biomedical tokenizer keeps joined (for
   example `non-small` and `IL-6`; see
   [ours-vs-lucene.md](ours-vs-lucene.md)). That is a structural difference
   in term statistics and document lengths, on the same axis as the field
   model, and it remains unmeasured.
4. **A fielded Lucene control.** A matched Lucene run over two weighted
   fields would say whether the gain is specific to our BM25F implementation
   or is what field weighting buys on this collection in general. It needs a
   separate fielded Anserini index; that pipeline was not attempted here and
   its exact CLI flags were not verified.

## Caveats

1. **Two fields, not the server's eight.** This is the BEIR preset's two
   non-zero weights. The server's default 8-field weighting over parsed
   fields (BriefTitle, OfficialTitle, Description, Conditions, Interventions,
   EligibilityText, Mesh) is a different model and was not measured.
2. **One collection, 75 queries, one run per configuration.** BM25 is
   deterministic (the plain run reproduced byte-for-byte), so there is no
   run-to-run error bar, but the intervals cover query sampling only. They do
   not cover the choice of collection, analyser or parameter grid.
3. **The qrels are pooled.** 35,832 judgments over 375,580 documents; an
   unjudged relevant document is scored non-relevant. recall@100 also has a
   judging ceiling (mean 0.6965 at 100), so the absolute recall numbers are
   not comparable to a densely judged collection.
4. **Stopwords still differ from Lucene.** Lucene removes English stopwords;
   we keep them. The stopword ablation measured +0.0040 nDCG@10 (p = 0.37),
   so this is not the explanation, but it is a remaining analyser difference.
5. **The per-occurrence row is archived, not regenerable.** It predates the
   current evaluator, scores exactly 0.3342 against the current qrels, and is
   recorded in `docs/logs/CP-PARITY.md`; it is the only equal-weighting
   measurement available.
6. **Memory, not speed, is the binding constraint for BM25F.** The first
   full-corpus attempt was OOM-killed (exit 137) after 1,373 s at
   7,432,860 kB anonymous RSS, with no run file. The successful attempt ran
   after adding an 8 GiB swapfile to the 7.9 GiB WSL VM: exit 0, 2,069 s,
   peak sampled RSS 7,432,012 kB. The swapfile was removed afterwards. The
   wall times (plain 1,161 s, BM25F 2,069 s) are not a performance
   comparison; BM25F was paging.
7. **The 0.3606 estimate is an extrapolation.** nDCG is not additive across
   configurations. The weak correlation between the field and qtf per-query
   deltas is a consistency check, not a proof.

## Reproduce

Measured with `target/release/beir_eval`, build of 2026-12-09 12:44, SHA-256
`fb7b9b824516fc6640b6803d3c4e4c7db583fd566ee5d92df415edf7c805df7d`. The two
fresh runs used that binary; the archived per-occurrence run predates it and
the Lucene run is Java (Anserini 2.4.0).

```sh
# plain, shipped policy (current binary)
./target/release/beir_eval \
  --corpus data/judged/trec/trec-ct-2021/beir/corpus.jsonl \
  --queries data/judged/trec/trec-ct-2021/beir/queries.jsonl \
  --out target/bench/runs/trec-abl-field-plain-dedup.run \
  --analysis porter --k1 1.2 --b 0.75 --hits 1000

# BM25F, title 2 / body 1, shipped policy
./target/release/beir_eval \
  --corpus data/judged/trec/trec-ct-2021/beir/corpus.jsonl \
  --queries data/judged/trec/trec-ct-2021/beir/queries.jsonl \
  --out target/bench/runs/trec-abl-field-bm25f-t2-b1-dedup.run \
  --analysis porter --k1 1.2 --b 0.75 --hits 1000 \
  --bm25f --title-weight 2 --body-weight 1

# paired significance (A = BM25F, B = plain)
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run target/bench/runs/trec-abl-field-bm25f-t2-b1-dedup.run \
  --baseline target/bench/runs/trec-abl-field-plain-dedup.run \
  --qrels data/judged/trec/trec-ct-2021/beir/qrels/test.tsv \
  --metrics ndcg@10,ndcg@100,mrr@10,recall@100 --significance
```

The archived per-occurrence run is scored with the same command by passing
`target/bench/runs/trec-ct-2021-porter.run` as `--run` and the Lucene run as
`--baseline`.

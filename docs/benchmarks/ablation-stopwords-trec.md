# Ablation: does dropping stopwords close the engine gap?

Date: 2026-12-09. Collection: TREC Clinical Trials 2021 (375,580 trials, 75
patient queries, 35,832 judgments). Parameters: k1=1.2, b=0.75 (our default).
Evaluator: `beir_eval` + `eval.cli` with the served duplicate-term policy.

## Hypothesis

Lucene's `DefaultEnglishAnalyzer` removes English stopwords; our Porter
configuration keeps them. If that difference explained the 0.0302 nDCG@10 gap
measured at equal query weighting, adding stopword removal should close it.

## Result: the hypothesis does not hold

| Analysis | nDCG@10 | nDCG@100 | MRR@10 |
|---|---|---|---|
| Porter, no stopwords (shipped) | 0.4349 | 0.2990 | 0.8063 |
| Stopwords + Porter | **0.4389** | **0.3080** | **0.8235** |

Paired bootstrap over the 75 queries, 10,000 resamples, seed 42:

- nDCG@10 delta **+0.0040**, 95% CI [-0.005, +0.013], **p = 0.37** (permutation 0.378), Cohen's d_z 0.10.

So stopword removal is worth about four thousandths of nDCG@10 and the interval
crosses zero. It is not the explanation for the gap, and it is not a
statistically defensible improvement on its own.

It does help the other two metrics (MRR +0.017, nDCG@100 +0.009), which suggests
it removes noise from the deep ranking without changing the top of the list.
That is a plausible reason to adopt it anyway, but it must be reported as
"helps recall-oriented metrics, neutral on nDCG@10", not as a win.

## What this rules out, and what is left

Ruled out: stopwords as the cause of the 0.0302 gap.

Still open, in order of suspicion:

1. **Field model.** We can score 8 fields with BM25F weights (the server preset currently gives only title 2.0 and body 1.0 non-zero); Anserini's baseline
   concatenates title and text into one field. That is a structural difference
   in the scorer, not a parameter.
2. **Document-length normalisation.** Lucene's BM25 uses `discountOverlaps`
   and per-field length norms; our concat path may differ in how a document's
   length is computed.
3. **Query-side analysis details** other than stopwords (possessives, numeric
   tokens, hyphen handling after the analyzer unification).
4. **The qtf comparison itself.** Lucene applies a `BoostQuery(term, count)`;
   our equal-weighting number was produced by an evaluator that has since been
   changed to the single-occurrence policy. A clean re-measurement would need a
   flag to restore per-occurrence scoring for the comparison only.

## Recommendation

Do not adopt stopwords on the strength of nDCG@10. If it is adopted, do it for
the MRR/nDCG@100 gain and say so. The next real experiment is a field-model
ablation: BM25F versus a single concatenated field, which is the
like-for-like comparison against the Lucene baseline and the one most likely to
explain the remaining gap.

## Reproduce

```sh
./target/release/beir_eval --corpus data/judged/trec/trec-ct-2021/beir/corpus.jsonl \
  --queries data/judged/trec/trec-ct-2021/beir/queries.jsonl \
  --out target/bench/runs/trec-abl-stop+porter.run \
  --analysis stop+porter --k1 1.2 --b 0.75 --hits 1000
PYTHONPATH=python .venv/bin/python -m eval.cli \
  --run target/bench/runs/trec-abl-stop+porter.run \
  --baseline target/bench/runs/trec-abl-porter.run \
  --qrels data/judged/trec/trec-ct-2021/beir/qrels/test.tsv \
  --metrics ndcg@10 --significance
```

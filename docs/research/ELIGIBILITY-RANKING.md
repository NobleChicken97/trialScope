# Eligibility ranking on TREC-PM 2019: diagnosis, state of the art, and a recommendation

Recorded: 2026-12-11. Read-only analysis of the artifacts described in
`docs/benchmarks/eligibility-trec-pm.md` (parser 2.1.0 rules, 8,567 judged
trials, `pairs.jsonl`, `conditions.json`, `qrels.tsv`), the official TREC-PM
2019 overview, the TrialGPT and PRISM papers, the TREC Clinical Trials 2021
results, and the 2017/2018 TREC-PM qrels already present in the repo.

No code was changed. The new measurements in §1.2 and §1.3 are analyses over
existing artifacts; §7 records exactly how they were produced and where the
tokenizer differs from the benchmark doc.

This document answers one question: **given that the rule matcher's F1 is
0.0755 against a 0.072 trivial baseline, what would make TrialScope's output
actually rank?** It is not about the safety filter, which works and should be
kept.

---

## 0. Recommendation in five lines

1. **Stop trying to make the three-valued verdict rank.** It is a safety
   classification with 91% of pairs in one bucket and no within-bucket score;
   measured as an ordering it is statistically indistinguishable from random
   (nDCG@10 0.130 vs 0.131, paired 95% CI −0.035…+0.030).
2. **Rank on disease + gene/variant relevance.** A 20-line string scorer over
   the trial's condition, title, summary and eligibility text reaches
   nDCG@10 0.384 and P@10 0.152, versus 0.130/0.050 for the shipped verdict;
   +0.269 nDCG@10, 95% CI +0.20…+0.34, winning on 34 of 38 queries.
3. **Keep the verdict as a filter and an explanation, not a ranker.** It is
   99.7% precise when it says ineligible and loses 0.4% of eligible trials;
   adding it on top of disease+gene changes nDCG@10 by +0.002 (18/38 wins),
   and adding the unknown count makes ranking worse.
4. **Evaluate the eligibility claim on criterion-level labels, not TREC-PM
   grades.** The PM grades are topical relevance (disease exact/more specific,
   gene exact, demographic), not "the patient meets the criteria" — the track
   says so explicitly. TrialGPT's public 1,015 patient–criterion annotations
   and an in-house gold set (B1) are the right instruments.
5. **Do not train a ranker on 40 queries, and do not claim small deltas on
   them.** Leave-one-query-out LightGBM improved nDCG@10 by +0.015 (17/38
   wins) over the heuristic while in-sample it scored 0.668 — a 0.31 overfit
   gap. The published TREC-PM 2019 LETOR run trained on the same-year gold
   collapsed from 0.645 to 0.215 infNDCG. Use 2017/2018 as development data
   (117 queries, 1,794 eligible trials in total).

---

## 1. Why the rule matcher cannot rank

### 1.1 The verdict has no order to give

The endpoint returns one of three verdicts. After the 2.1.0 fixes the
distribution on 12,994 judged pairs is:

| Verdict | Pairs | Share | Eligible (grade 2) | Eligible share | 95% CI |
| --- | --- | --- | --- | --- | --- |
| `likely_eligible` | 509 | 3.9% | 22 | 4.3% | 2.9–6.5% |
| `possibly_eligible` | 11,800 | 90.8% | 461 | 3.9% | 3.6–4.3% |
| `likely_ineligible` | 685 | 5.3% | 2 | 0.3% | 0.08–1.1% |
| All judged | 12,994 | 100% | 485 | 3.7% | 3.4–4.1% |

Three facts follow directly:

1. **The positive signal is not distinguishable from the base rate.**
   `likely_eligible` is 4.3% eligible against a 3.7% base rate; a two-sided
   exact binomial test on 22/509 against p=0.037 gives p≈0.48. The "most
   confident" bucket is one extra eligible trial in 170.
2. **The negative bucket is clean but small.** 0.3% eligible is a real signal,
   but it covers 685 of 12,994 pairs (5.3%). A clean 5% tail cannot order the
   other 95%.
3. **90.8% of pairs share one label.** Even if the bucket order were perfect,
   the ranking would be decided by how ties inside `possibly_eligible` are
   broken — and the response carries no score for that.

This is why the F1 moved only from 0.074 to 0.0755 when false exclusions fell
53×: the fixes changed the *tail*, not the *order*. The engine became a safe
exclusion filter, which is a genuine result, but a filter is not a ranker.

### 1.2 The measured proof: the verdict orders like noise

To test the ordering rather than the binary decision, I scored the judged pool
per query with nDCG@10 (graded gains 2^g−1, so grade 1 contributes gain 1),
using the verdict as the sort key and a random order for ties. The judged pool
is the oracle candidate set, so this measures ranking, not retrieval.

| Ranker (within the judged pool) | nDCG@10 | 95% CI | P@10 | P@10 95% CI |
| --- | --- | --- | --- | --- |
| Random order | 0.1306 | ±0.052 | 0.0404 | ±0.025 |
| **Shipped verdict (3 buckets)** | **0.1296** | ±0.052 | **0.0503** | ±0.035 |
| Fewer unknowns first | 0.1213 | ±0.050 | 0.0498 | ±0.033 |
| Disease token match (condition field) | 0.1545 | ±0.055 | 0.0713 | ±0.044 |
| Gene symbol in title | 0.2958 | ±0.085 | 0.0889 | ±0.045 |
| Disease + gene | 0.3835 | ±0.085 | 0.1521 | ±0.069 |
| Disease + gene + variant | 0.3991 | ±0.089 | 0.1719 | ±0.075 |
| Disease + gene + verdict | 0.3853 | ±0.087 | 0.1568 | ±0.071 |
| Disease + gene + low unknown | 0.3554 | ±0.087 | 0.1439 | ±0.067 |
| Oracle (grade order) | 1.0000 | — | 0.4605 | ±0.131 |

Paired comparisons over the same 38 queries:

| Comparison | Δ nDCG@10 | 95% CI (paired bootstrap) | Queries won |
| --- | --- | --- | --- |
| Shipped verdict − random | −0.0010 | −0.0345 … +0.0303 | 13/38 |
| Shipped verdict − random, P@10 | +0.0101 | −0.0123 … +0.0329 | 10/38 |
| Disease+gene+variant − verdict | **+0.2694** | **+0.1974 … +0.3443** | **34/38** |
| Disease+gene+variant − verdict, P@10 | +0.1216 | +0.0699 … +0.1821 | 25/38 |
| Add variant to disease+gene | +0.0156 | −0.0030 … +0.0411 | 7/38 |
| Add verdict to disease+gene | +0.0018 | −0.0186 … +0.0212 | 18/38 |
| Add low-unknown to disease+gene | −0.0281 | −0.0651 … +0.0089 | 12/38 |

The verdict is not "weakly predictive"; as an ordering it is **not
distinguishable from a random permutation** on either metric. The 0.050 P@10
versus 0.040 random is a 0.010 absolute lift with a CI that crosses zero. The
clean negative bucket cannot compensate for the fact that the positive side has
no order.

Two further observations matter for any future design:

- **The unknown count is not a confidence signal.** Sorting by fewer unknowns
  first is *worse* than random (0.121 vs 0.131). The matcher's abstention
  volume tracks criterion count and trial verbosity, not match quality.
- **Tie handling is worth more than most modelling choices.** The same
  disease+gene scorer scores 0.346 with alphabetical tie-breaking and 0.384
  with random tie-breaking — a 0.038 swing, larger than the entire measured
  effect of the verdict. Any ranking claim must fix and declare its tie
  policy.

### 1.3 The mechanism: the wrong input, three times

The measured behaviour is not a threshold problem. It is three input problems
stacked:

1. **The matcher reads criteria, not the trial's identity.** The rule engine
   never looks at the trial's condition field (the benchmark doc says so
   explicitly), and the store's `conditions` field is empty because of the
   `ir_datasets` quirk, so even a conditions-aware matcher would need the
   re-extracted `conditions.json` or the XML. A trial for an unrelated disease
   with generic criteria ("age ≥ 18") is `likely_eligible`. This alone explains
   precision 0.039: the 10,809 grade-0 pairs are, by the track's own definition,
   pairs where the disease is wrong, the gene is wrong, or the demographic is
   incompatible, and the matcher has no disease or gene input to separate them.
2. **The profile cannot decide most criteria.** Only age, sex and condition
   criteria are decidable from the terse pm profile — 75,311 of 234,588
   criteria, **32.1%**. Medication, lab, pregnancy and performance status are
   `Unknown` by construction. Median 26–27 unknowns per pair. The verdict is
   the aggregate of a third of the evidence.
3. **The gene/biomarker was inert until 2.1.0, and still does not rank.** Every
   2019 query carries a gene/variant; parser 2.1.0 now carries it as a
   biomarker, but the matcher treats a biomarker criterion as unknown without
   profile data and never uses the gene as a *ranking* feature. On this qrels
   set the gene is not a side detail: a gene symbol match in the trial text
   lifts the eligible rate from 1.1% to 11.8% (107/9,802 gene-negative pairs vs
   378/3,194 gene-positive pairs), and disease+gene is the strongest ranker
   measured.

The fixes addressed the false-exclusion mechanism (coarse condition slots on
the wrong side of an exclusion, age bounds read from non-age text) and did it
well: 0.4% false exclusions, 99.7% exclusion precision. They did not, and could
not, give the verdict an ordering, because the missing input is not a rule
detail — it is the trial's disease and gene.

### 1.4 What the grade actually rewards (a correction to the record)

`docs/benchmarks/eligibility-trec-pm.md` states "2 = eligible — the patient
meets the trial's criteria; 1 = excluded — the patient is excluded by a
criterion". The official TREC-PM 2019 overview defines the grades differently:

> "**Definitely Relevant**: The result should: be either Human PM or Animal PM;
> have a Disease assignment of Exact or More Specific; have at least one Gene
> is Exact; the Demographic is either Exact or Not Discussed.
> **Partially Relevant**: Largely the same as Definitely Relevant, but with the
> exception that Disease can also be More General and Gene can also be Missing
> Variant or Different Variant."
> — Roberts & Demner-Fushman, *Overview of the TREC 2019 Precision Medicine
> Track*, §5.2

And the overview is explicit that the topics cannot support an eligibility
judgment:

> "Not only do the topics provided to the participants not contain the
> necessary information to decide what factors are more/less relevant (e.g.,
> the patient's previous treatments), in many ways it isn't realistic to
> assign the IR system this responsibility."
> — same source, §5.2

So on TREC-PM 2019:

- **Grade 2 is "topically on-target"** (right disease specificity, right gene,
  compatible demographic), not "meets every inclusion criterion".
- **Grade 1 is "partially on-target"** (broader disease, wrong variant), **not
  "explicitly excluded"**. The 2-vs-1 view in the benchmark doc is DR vs PR,
  not eligible vs excluded.
- The qrels simply do not contain a criterion-level eligibility label. Nothing
  measured on them can validate criterion reasoning.

Consequently the benchmark's 2-vs-1 view ("eligible vs explicitly excluded")
is DR vs PR: the negative class is *partially on-target* trials, not
exclusions, and the DR+PR subset contains no off-target trials at all. Its
recall 0.996 is therefore not a safety result; the safety result is the 0.4%
false-exclusion rate over all 12,994 pairs.

This reframes the whole problem. The benchmark is not a weak eligibility
ranker test; it is a **relevance ranker test that the rule engine was never
built to pass**. The measured 0.0755 is a relevance F1, and the reason it is
near the trivial baseline is that relevance here is disease+gene matching,
which the engine does not do. Section 1.2 shows that when the engine's output
is replaced by the signal the label actually encodes, the same 38 queries
produce 0.38 nDCG@10 and 0.15 P@10.

The practical consequence: **TrialScope needs two claims and two evaluations,
not one.** A relevance/retrieval claim on TREC-PM (legitimate, and the one the
40 queries can support for large effects) and an eligibility-adjudication
claim on criterion-level labels (TrialGPT annotations or an in-house gold set).
Conflating them is what produced the current impasse.

---

## 2. Published state of the art on this task

### 2.1 TREC-PM 2019 itself: what strong systems achieved

The 2019 track had 40 topics; 12 teams submitted 53 clinical-trial runs; NIST
made 14,188 clinical-trial judgments, of which Table 3 breaks out 485 DR, 1,700
PR and 11,637 NR, over a 241,006-trial corpus. The primary metrics were P@10,
infNDCG and R-precision.

Best run per metric (top run per participant, from the overview's Table 6).
The track's graded metric is **infNDCG**, not nDCG@10; the two are not
interchangeable, and the table below must not be compared to nDCG@10 numbers
elsewhere in this document.

| Metric | Best | Score | 10th place |
| --- | --- | --- | --- |
| infNDCG | julie-mug `jlctgenes` | **0.6451** | 0.4320 (WCMC) |
| P@10 | CCNL `ccnl_trials1` | **0.5947** | 0.3658 (WCMC) |
| R-prec | julie-mug `jlctprec` | **0.4820** | 0.3230 (WCMC) |

The best infNDCG run is the most instructive artifact in the
literature for this problem. JULIE Lab's best infNDCG/R-prec run was a
**weighted Elasticsearch query over disease (with synonyms and hypernyms),
gene (with synonyms), gene variant, and a gene-tagger field**, not a criteria
matcher and not a learned ranker. Their own report says the best result came "with a
baseline retrieval strategy", and that LETOR **worsened** results:

| JULIE run | Training data | infNDCG | P@10 |
| --- | --- | --- | --- |
| `jlctgenes` (baseline + extracted gene field) | none | **0.6451** | 0.5474 |
| `jlctphrase` | none | 0.6244 | 0.5474 |
| `jlctletor` | 2017+2018 official qrels | 0.6243 | 0.5421 |
| `jlctltrin` | 2019 internal gold (403 trials) | **0.2150** | **0.0553** |

Two things are established by this table:

- **The task is solvable to ~0.6 P@10 by entity-aware retrieval**, and the
  entities are disease and gene — exactly what TrialScope's matcher ignores.
- **Supervised ranking on a same-year small sample collapses** (0.215/0.055).
  Training on prior-year qrels is neutral-to-slightly-negative. This is
  published evidence for the leave-one-query-out result in §3.1 and for using
  2017/2018 as development data rather than training on 2019.

Caveat: these are full-corpus runs with pooled judgments, so their P@10 is not
comparable to the within-pool P@10 in §1.2. They are comparable in direction,
not in level.

### 2.2 TrialGPT (NIH): the strongest published LLM result

TrialGPT (Jin et al., *Nature Communications* 2024; arXiv 2307.15051) is the
reference point for LLM-based matching:

- **Criterion-level accuracy 87.3%** on 1,015 manually annotated
  patient–criterion pairs; inclusion criteria 89.9%, exclusion criteria 85.9%;
  expert performance 88.7–90.0%. The paper reports accuracy and confusion
  matrices, not a single headline precision/recall pair; the per-class
  breakdown is in its Fig. 3.
- **Ranking: nDCG@10 0.7275, P@10 0.6699** for GPT-4 TrialGPT-Ranking
  (combined linear + LLM aggregation). The strongest non-LLM baseline,
  BioLinkBERT trained on MedNLI, scores nDCG@10 0.4797 and P@10 0.4281 on the
  same setup.
- **Retrieval: >90% of relevant trials recalled using <6% of the collection.**
- Evaluated on three cohorts of 183 patients with >75,000 trial annotations
  (SIGIR 2016, TREC CT 2021 with 75 patients, TREC CT 2022 with 50).
- In a pilot user study, **42.6% less human screening time**; per-pair
  screening took 32.7–37.8 s with the tool versus 57.5–65.4 s without.

Three caveats decide how much transfers to TrialScope:

1. TrialGPT consumes a **full clinical note**. Its 87.3% is evidence that
   criterion adjudication is tractable when the patient evidence exists. A
   terse pm profile (age, sex, disease, gene) contains none of the labs,
   treatments, stage or comorbidity the criteria ask about, so the same model
   on the same criteria would be forced to `unknown` for the majority.
2. The paper explicitly says its ranking numbers "are not directly comparable
   to the results of TREC CT participating systems" because it used realistic
   corpus sizes and averaged over three cohorts.
3. It is a **three-module pipeline** (retrieve → criterion matching → rank),
   and the ranking gain comes from aggregating criterion-level judgments, not
   from a single eligibility score. That architecture is the recommendation in
   §4, not a single LLM call per pair.

The criterion annotations are public
(`ncbi/TrialGPT-Criterion-Annotations` on Hugging Face, linked from the paper),
which makes them usable as an external criterion-level test set.

### 2.3 PRISM and the prospective LLM screening evidence

- **PRISM** (Gupta et al., *npj Digital Medicine* 2024) evaluates end-to-end
  matching on real EHRs. Its fine-tuned 14B model, OncoLLM, reaches **63%
  criteria/question-level accuracy** versus 53% for GPT-3.5; top-3 ranking
  65.3% versus 61.2%; NDCG 68% versus 62.6% on 98 ground-truth patient–trial
  pairs expanded to 980 with negatives. The paper says GPT-4 was **not
  evaluated for ranking because of the cost of matching 1,000 patient–trial
  pairs** — a direct statement that per-pair LLM adjudication at this scale is
  budget-relevant, not free.
- **RECTIFIER** (Unlu et al., *NEJM AI* 2024; the system behind the 2025 *JAMA*
  randomized trial) reports overall eligibility **sensitivity 92.3% /
  specificity 93.9%** across 13 eligibility questions with full EHR notes,
  versus 90.1% / 83.6% for study staff. That is a false-negative rate of 7.7%
  and a false-positive rate of 6.1% — strong for a screening aid, and measured
  with the patient evidence available. The randomized trial (n=4,476) then
  found AI-assisted prescreening determined eligibility faster
  (subdistribution HR 1.78), with an eligibility rate of **20.4% versus 12.7%**
  manual and 35 versus 19 enrollments. That is a recall-oriented operating
  point: the tool surfaced more potentially eligible patients, and the paper
  does not claim those extra patients were all eligible.

These establish that LLM adjudication is credible with full notes — RECTIFIER's
92.3%/93.9% is a real sensitivity/specificity result — and that cost is a
first-order design constraint. Neither transfers to TrialScope's pm profile:
both consume full EHR notes and a small number of questions, and neither
reports a criterion-level result on the TREC-PM topics.

### 2.4 TREC Clinical Trials 2021: the adjacent task

TREC CT 2021 (75 patient vignettes, same ClinicalTrials.gov corpus, pooled
judgments) is the modern version of this task. Across the 113 submitted runs
recorded on the NIST results page:

| Statistic | nDCG@10 |
| --- | --- |
| Best run (TDMINER) | **0.715** |
| 90th percentile | 0.515 |
| Median | **0.342** |
| Mean | 0.339 |

For context, TrialScope's own BM25 retrieval scores **0.4349 nDCG@10 on CT
2021** (`docs/benchmarks/trec-collections.md`), above the median and below the
top. So the retrieval layer is already competitive; the gap is not "TrialScope
cannot rank trials", it is "the eligibility verdict is being asked to do a job
the retrieval layer should do".

### 2.5 What the literature does not establish

- **No published work validates criterion-level eligibility ranking on
  TREC-PM 2019.** The track has no criterion labels and its topics lack the
  patient data; every credible eligibility number in the literature comes from
  a different label set (TrialGPT annotations, PRISM's 98-pair set, TREC CT
  grades).
- The LLM-recruitment survey (arXiv 2506.15301) criticises the field for
  relying on proprietary models and weak evaluation benchmarks. TrialScope's
  TREC-PM result is, unintentionally, an example of the second failure mode:
  a relevance benchmark interpreted as an eligibility benchmark.
- No paper reports a supervised ranker trained on ~40 queries that beats an
  entity-aware baseline on this task. The one published attempt trained on a
  403-trial same-year sample (JULIE's LETOR on 2019 internal gold) lost 0.43
  infNDCG.

---

## 3. Four candidate approaches

All four are assessed on the same axis: can they produce an ordering that the
TREC-PM 2019 qrels reward, at what cost, and what evaluation would make the
claim honest. "Expected quality" is measured where a measurement exists,
otherwise marked **projection**.

| | Approach | Expected nDCG@10 (2019, in-pool) | Expected P@10 | Cost / 1,000 pairs | Latency / pair | Evaluation needed |
| --- | --- | --- | --- | --- | --- | --- |
| A | Supervised LTR on the 40 queries | 0.361 **measured** (LOO); 0.668 in-sample | — (not scored) | ~$0 inference; label cost | <1 ms | LOO by query; held-out collection; in-sample vs LOO gap |
| B | Zero-shot LLM adjudicator | 0.25–0.45 **projection** on pm profiles; 0.73 published with full notes (different task) | 0.10–0.18 projection | $0.25–$138 projection | 1–3 s single-call; 14–41 s per-criterion sequential, projection | Criterion-level gold set; per-class P/R; ECE; cost cap |
| C | Disease/biomarker hard prefilter | 0.155 **measured** (condition-only); F1 0.12–0.15 | 0.071 | ~$0 | <1 ms | Pair-level P/R/F1 and eligible loss; gate sweep |
| D | Hybrid: relevance ranker + rule filter + LLM on top-K | **0.38 measured** (token baseline); 0.42–0.50 with ontology **projection** | 0.152 measured; 0.17–0.20 projection | $0 for ranker; LLM only on displayed top-K | <1 ms ranker; LLM only top-K | 2017/18 dev, 2019 test; paired bootstrap; separate criterion-level eval |

### 3.1 A — Supervised learning to rank on the 40 queries

**What it is.** Train a pairwise/listwise ranker (LambdaMART/LightGBM) on the
judged pairs, using features such as disease match, gene match, verdict,
unknown count, violated count and the suppression flag; evaluate
leave-one-query-out.

**Measured.** I ran exactly this: LightGBM `lambdarank`, 9 features, 38 folds,
37 queries train / 1 test. Against the same disease+gene heuristic with
alphabetical tie-breaking:

| Model | nDCG@10 | Note |
| --- | --- | --- |
| Heuristic disease+gene | 0.3460 | baseline, deterministic |
| LOO LightGBM | **0.3607** | +0.0147, 17/38 wins; bootstrap 95% CI 0.263–0.462 |
| In-sample LightGBM | **0.6679** | +0.307 over LOO — pure overfit |

The learned model's top feature by split count is `unknown_count` (867 splits),
i.e. it spends most of its capacity learning the matcher's abstention
artefact, not a transferable signal.

**Published corroboration.** JULIE's LETOR trained on the 2019 internal gold
(403 trials) scored infNDCG 0.2150 / P@10 0.0553 versus 0.6451 / 0.5474 for the
untrained entity baseline. Training on 2017+2018 was neutral (0.6243/0.5421).
The lesson is consistent across both experiments: with ~40 queries, a learned
ranker either memorises the queries or does nothing.

**Verdict.** Reject as a ranking strategy. Keep the LOO harness as a diagnostic
and as a guard against adding features that only work in-sample. If supervised
ranking is ever revisited, it must train on 2017+2018 and test on 2019, and it
must beat the entity baseline out of sample — the published attempt did not.

**Cost.** LightGBM inference is microseconds per pair; training is seconds.
The real cost is labels and the risk of a false claim.

**Latency.** <1 ms/pair on CPU.

**Evaluation design.** Leave-one-query-out (never a random pair split, which
leaks queries), report the in-sample/LOO gap, and require a held-out
collection before any claim.

### 3.2 B — Zero-shot LLM adjudicator with structured output

**What it is.** For each criterion (or for the whole trial in one call), ask an
LLM for `satisfied / violated / unknown` plus a rationale and evidence span;
aggregate to a trial-level score; calibrate the score.

**Expected quality.** Published evidence with full notes: 87.3% criterion
accuracy (TrialGPT), 63% trial-level accuracy for a fine-tuned 14B model
(PRISM), and 92.3% sensitivity / 93.9% specificity at the trial level
(RECTIFIER, 13 questions). On the pm profile the information needed is absent
for ~68% of criteria (measured), so the model's honest output is `unknown` for
most of them. A model that instead *guesses* would raise apparent recall and destroy
precision — the exact failure mode the rule matcher already has. My projection
for this dataset is nDCG@10 0.25–0.45: better than the verdict because it can
reason about disease specificity and gene/variant synonyms, worse than a
purpose-built relevance ranker because it is optimising the wrong target. This
is a projection, not a measurement.

**Cost per 1,000 pairs.** Measured inputs: 27.4 criteria/trial, mean criterion
108 characters (~27 tokens). Two designs, two price tiers, all **projections**
(prices are illustrative; substitute current ones):

| Design | Tokens per 1,000 pairs | At $0.15/M in, $0.60/M out | At $2.50/M in, $10/M out |
| --- | --- | --- | --- |
| One call per criterion, terse pm profile | ~10.4M in / 1.6M out | ~$2.5 | ~$42 |
| One call per criterion, full clinical note | ~48.8M in / 1.6M out | ~$8.3 | ~$138 |
| One call per pair (all criteria in one prompt) | ~1.1M in / 0.2M out | ~$0.28 | ~$4.7 |

The per-criterion design is what buys faithful, auditable explanations; the
single-call design is 10–30× cheaper but loses per-criterion evidence. PRISM's
statement that GPT-4 was too expensive for 1,000 pairs is the published
warning that the top tier of this range is real.

**Latency.** A single call is ~1–3 s; 27.4 sequential criterion calls are
~14–41 s per pair, reducible to ~2–5 s with 8-way concurrency. All
projections; TrialGPT reports human screening time (32.7–37.8 s/pair with the
tool), not model latency.

**What it cannot do.** It cannot make the pm profile contain labs, prior
treatments, stage or performance status. On TREC-PM 2019 it can only be a
better *relevance* judge, which is an expensive way to approximate the
disease+gene scorer. Its real value is criterion-level explanation and
coverage on a complete profile, which is a different claim on a different
label set.

**Evaluation design.** Criterion-level, not PM ranking: TrialGPT's public 1,015
patient–criterion annotations as an external check, plus an in-house gold set
with inter-annotator agreement (B1). Report per-class precision/recall,
false-exclusion on judged-eligible, ECE before/after temperature scaling, and
measured dollars per 1,000 adjudications. Promote prompts on 2017/2018, test on
2019; never select prompts on the test queries.

### 3.3 C — Disease/biomarker gate as a hard prefilter

**What it is.** Drop any trial whose condition does not match the query disease
(and optionally whose text does not mention the gene/variant) before matching.

**Measured.** This was already measured two ways, and both say the same thing:

| Gate | Precision | Recall | F1 | Eligible lost |
| --- | --- | --- | --- | --- |
| Condition-only, exact tokens (benchmark doc) | — | — | **0.153** | **31.6%** (153/485) |
| Condition-only, my tokenizer | 0.0668 | 0.7691 | 0.1229 | 23.1% (112/485) |
| Union: condition OR gene, my tokenizer | 0.0640 | 0.9526 | 0.1200 | **4.7%** (23/485) |

The two ends of the trade-off are now explicit: a *safe* gate (lose <5% of
eligible) admits 54% of all negative pairs, so it barely improves precision; a
*selective* gate (condition-only) loses a quarter to a third of eligible
trials. There is no threshold where a hard gate is both safe and useful. This
is the same conclusion the benchmark doc reached with the unknown-count sweep.

**Verdict.** Do not use it as a hard prefilter. Use the same signal as a
**ranking feature** — where it is worth +0.269 nDCG@10, versus an F1 of only
0.12–0.15 as a filter. The distinction between "filter" and "feature" is the
single most important design decision in this document.

**Cost.** Zero; string matching is microseconds.

**Latency.** <1 ms/pair.

**Evaluation design.** Pair-level precision/recall/F1 with the eligible-loss
column always reported next to F1, plus a gate-threshold sweep. A gate that
loses >2% of eligible trials should not ship, regardless of its F1.

### 3.4 D — Hybrid: relevance ranker + rule filter + LLM on the top-K

**What it is.** Three layers, each doing the job it is good at:

1. **Rank by relevance.** Disease (synonym/subtype-aware) + gene/variant match
   over title, summary, eligibility text and the trial's condition, combined
   with BM25 over title+summary. This is the layer the qrels actually measure.
2. **Filter/demote with the rules.** Run the eligibility matcher on the
   ranked candidates; demote `likely_ineligible` pairs and attach the
   criterion-level explanation. The gate is 99.7% precise and loses 0.4% of
   eligible — as a *demotion on an already-ranked list* that is acceptable;
   as a hard prefilter it is not.
3. **Adjudicate the top-K with an LLM (optional).** For the 20–50 displayed
   candidates, use an LLM to produce criterion-level evidence and resolve
   criteria the rules cannot. Cost scales with displayed pairs, not with the
   corpus.

**Expected quality.** Measured token baseline: nDCG@10 0.384, P@10 0.152
(+0.269 over the verdict, 95% CI +0.20…+0.34, 34/38 wins). Projection with
ontology-aware disease matching and BM25: 0.42–0.50 nDCG@10, P@10 0.17–0.20.
The projection is grounded in the measured headroom: the union gate recalls
95.3% of eligible trials while the condition-only gate recalls 76.9%, so
synonym/subtype handling is worth roughly 18 points of eligible recall, and
the remaining 4.7% loss is the ceiling on any disease/gene-only ranker.

**Cost per 1,000 pairs.** ~$0 for layers 1–2; layer 3 only on displayed pairs,
so the per-1,000-*scored* cost is the same as B but the volume is 20–50 pairs
per query instead of the whole corpus. At 1,000 displayed pairs, the
single-call tier is ~$0.25–$4 (projection).

**Latency.** <1 ms for the ranker; LLM only for the visible page (1–3 s per
pair, parallelisable).

**Evaluation design.** The full protocol in §6: 2017/2018 development, 2019
test, nDCG@10/P@10 with paired bootstrap, filter-on/filter-off ablation,
criterion-level evaluation separately.

---

## 4. Recommendation

### 4.1 The decision

**Adopt D. Rank by disease+gene relevance, keep the verdict as a filter and
explanation, and split the evaluation into a relevance claim and an
eligibility claim.**

The reasoning is a chain of measured facts, not a preference:

1. The PM qrels reward disease specificity + gene exactness + demographic
   compatibility (§1.4, official definition).
2. The rule matcher does not read the trial's disease or gene as ranking
   inputs and cannot decide 68% of criteria from the pm profile (§1.3).
3. Consequently its verdict orders like random (0.130 vs 0.131 nDCG@10,
   paired CI crossing zero) while a disease+gene scorer reaches 0.384
   (§1.2).
4. The verdict adds nothing on top of disease+gene (+0.002, 18/38 wins), so it
   should not be in the ranking function; but it is a precise filter (99.7%)
   and a good explanation, so it should stay in the pipeline.
5. A hard disease gate is either unsafe or unselective (F1 0.12–0.15), so the
   same signal must be a feature, not a filter (§3.3).
6. Supervised ranking on 40 queries does not generalise (LOO +0.015, in-sample
   +0.31 over LOO) and the published same-year LETOR collapsed to 0.215
   infNDCG (§3.1).
7. The LLM is the right tool for criterion-level adjudication with a complete
   profile (87.3% published), not for ranking a terse profile, where it is
   information-limited and costs $0.28–$138 per 1,000 pairs versus ~$0 for the
   entity ranker (§3.2).

What this means for the product's claim:

- **Claim that can be made after P1:** "On TREC-PM 2019, ranking by normalized
  disease+gene relevance improves nDCG@10 from 0.13 (verdict order) to ~0.38,
  with a paired 95% CI of +0.20…+0.34 and 34/38 query wins; the rule verdict
  is retained as a 99.7%-precise exclusion filter that loses 0.4% of eligible
  trials." That is a real, defensible, reproducible result.
- **Claim that cannot be made:** "Our eligibility matcher ranks eligible
  trials." The PM qrels do not measure that, and the verdict does not do it.
- **Claim that needs P3:** "On a criterion-level gold set, the adjudicator
  reaches [measured accuracy] with [measured false-exclusion rate] and a
  calibration error of [measured ECE]." That is the eligibility claim, and it
  needs criterion labels.

### 4.2 What 40 queries can and cannot support

This dataset is two datasets with very different precision:

**Pair level (n=12,994) is well estimated.** Precision 0.039 has a 95% CI of
±0.004; recall 0.996 has a 95% CI of 0.985–0.999; the false-exclusion rate 0.4%
is 2/485, CI 0.1–1.5%. Pair-level F1 and precision/recall comparisons are
trustworthy at the sub-percent level. This is why the safety-filter result is
solid.

**Query level (n=38) is not.** The measured per-query SD of nDCG@10 is
0.16–0.28, so the 95% CI on a single system's mean is about **±0.05 for a
near-random ordering and ±0.09 for the strong entity ranker**. For a paired
difference between two unrelated rankers (SD of the difference ≈0.24), 80%
power requires:

| Effect to detect | Queries needed (80% power) | Available |
| --- | --- | --- |
| Δ nDCG@10 = 0.05 | ~175 | 38 |
| Δ nDCG@10 = 0.10 | ~44 | 38 |
| Δ nDCG@10 = 0.15 | ~20 | 38 |
| Δ nDCG@10 = 0.05, highly correlated variants (SD≈0.06) | ~13 | 38 |

So the dataset can support **large** claims (the disease+gene effect, +0.27,
is 2.5× the detectable threshold) and **correlated** small claims (adding a
feature to an existing ranker, where the per-query differences are stable).
It cannot support "our system is 2 points better" between unrelated systems,
per-query or per-subtype claims, or any hyperparameter tuned on these 38
queries and reported on the same 38.

Three structural facts make the query-level numbers worse than the arithmetic
suggests:

- **10 of 38 queries have zero grade-2 trials.** Their P@10 is 0 no matter
  what the system does, and their nDCG@10 can only come from grade-1
  judgments. The mean P@10 ceiling on this qrel set is 0.46 even for an oracle
  (measured), not 1.0.
- **The median query has 4.5 eligible trials** (min 0, max 125). For half the
  queries the top-10 window is larger than the entire positive set, so one
  swap moves nDCG@10 by 0.1 or more.
- **Two of the 40 official topics are missing from the harness** (32 and 33,
  both all-negative, 826 judgments). The 38-query basis therefore removes two
  guaranteed zeros; including them would lower mean P@10 and nDCG@10 by about
  5% relative. The harness should either include them or state the 38/40
  basis in every table.

Honest phrasing for a paper or README: *"On 38 of the 40 TREC-PM 2019 topics
(the two all-negative topics are excluded; 10 of the 38 have no eligible
trial), nDCG@10 improves from 0.130 to 0.384, paired bootstrap 95% CI
+0.20…+0.34. Query-level metrics on this collection have a ±0.05–0.09
confidence interval; only effects larger than ~0.10 are interpretable."*

### 4.3 The cheapest power upgrade: 117 queries, not 40

The repo already contains the 2017 and 2018 qrels. Their corpora were not
downloaded, but the harness runs unchanged, and the gain is large:

| Collection | Queries | Pairs | Eligible | Notes |
| --- | --- | --- | --- | --- |
| TREC-PM 2017 | 29 | 13,019 | 436 | corpus not downloaded |
| TREC-PM 2018 | 50 | 14,188 | 873 | corpus not downloaded |
| TREC-PM 2019 | 38 (of 40) | 12,996 | 485 | measured |
| **Total** | **117** | **40,203** | **1,794** | |

117 queries is enough to detect Δ=0.10 with 80% power even for noisy
comparisons, and 2017/2018 give a clean development set that keeps 2019
untouched for the final claim. This is a better use of effort than any
modelling trick in this document, and it directly addresses the "small
dataset" constraint. Downloading two corpora is a day of work (the 2019 corpus
alone was 1.0 GB compressed; expect the order of 2 GB for the two years); the
harness is already collection-agnostic.

Recommended split: **2017+2018 = development** (79 queries), **2019 = test**
(38). Report per-collection and pooled; require the direction to hold in at
least two of the three collections before a claim.

---

## 5. Implementation plan

Ordered by dependency and by how much each step changes the evidence. Effort
is an estimate for one engineer familiar with the repo.

### P0 — Make the benchmark say what it measures (1–2 days)

- Correct the grade semantics in `docs/benchmarks/eligibility-trec-pm.md`
  (§1.4) and rename the views: "DR vs PR" and "DR vs rest", not
  "eligible vs excluded".
- Add nDCG@10 and P@10 to `scripts/eval_trec_pm.py`, with a fixed tie policy
  (declare it; random-with-seed or deterministic, but one of them).
- Add the missing baselines to every table: random order, always-eligible,
  disease-only, gene-only, disease+gene, oracle.
- Include topics 32/33 or state the 38/40 basis in the output.
- Report paired bootstrap CIs over queries, not just point estimates.

This step changes no model and makes every later claim honest. It is the
highest value per hour in the plan.

### P1 — Build the relevance ranker (1–2 weeks)

- Extract the trial's primary condition from the XML (or reuse
  `conditions.json`); do not rely on the store's empty `conditions`.
- Normalize disease terms: at minimum a synonym/subtype map for the pm
  vocabulary (colon↔colorectal, NSCLC↔non-small cell lung cancer, GIST↔
  gastrointestinal stromal tumor); the JULIE result shows weighted synonym
  queries are the winning move, and B5 (OMOP/SNOMED) is the principled version.
- Add gene/variant extraction from title, summary and eligibility text (the
  parser already emits a `biomarker` kind; reuse it rather than a new tagger).
- Score: `w1 * disease_match + w2 * gene_match + w3 * variant_match + BM25`,
  with weights tuned on 2017/2018 only.
- Evaluate on 2019 with §6. Expected: nDCG@10 0.38–0.47, P@10 0.15–0.20.

### P2 — Put the verdict in its proper place (3–5 days)

- Rank first, then run the matcher on the top-K (K = 50–100) per query.
- Demote (do not drop) `likely_ineligible`; keep `exclusion_suppressed` and the
  criterion explanation in the response.
- Measure the filter-on/filter-off ablation: the eligible recall cost should be
  ≤1%, and the exclusion precision should stay ≥0.99.
- Surface the unknown budget per trial (B7): "12 of 27 criteria evaluated" is
  more honest than a verdict with no coverage number.

### P3 — Criterion-level adjudication (3–6 weeks, optional until P2 ships)

- Use the LLM only on the displayed top-K, with a schema-constrained output
  (`satisfied / violated / unknown` + evidence span + rationale), a per-request
  token cap and a per-query budget.
- Evaluate on TrialGPT's public annotations and on an in-house gold set (B1:
  300–800 criteria, two annotators, κ). Report per-class P/R, false-exclusion,
  ECE and dollars per 1,000 adjudications.
- Calibrate on 2017/2018, test on 2019. Pin the model version and cache by
  criterion hash.

### P4 — Parser and reasoning depth (later, only if P3 shows a ceiling)

- B2 learned tagger after B1 exists; it improves the 9.65% unstructured rate
  and kind macro-F1 0.778, which is a parser-quality claim, not a ranking one.
- B6 temporal/numeric reasoning after the profile carries lab values and
  treatment history; without those fields it cannot be exercised.
- B5 OMOP normalization is the durable version of P1's synonym map; SNOMED
  licensing is the gate.

**Do not do:** train a ranker on the 40 queries; use the disease gate as a hard
prefilter; tune prompt variants on 2019 and report 2019; claim eligibility
quality from PM grades.

---

## 6. Evaluation protocol

### 6.1 Metrics and definitions

**Pair level (well estimated, n=12,994).**

- Precision, recall, F1 for grade 2 vs 0+1, and separately 2 vs 1 (DR vs PR).
- False-exclusion rate: eligible pairs predicted ineligible / all eligible.
  Always reported next to exclusion precision and grade-1 recall.
- Calibration: eligible share per verdict bucket with Wilson CIs; ECE if a
  score is produced.

**Query level (wide error bars, n=38).**

- nDCG@10 with graded gains 2^g−1 (state the gain function; PM's official
  infNDCG uses graded 2/1/0 and is a different metric).
- P@10 (strict grade-2) and MRR@100.
- Mean over queries with a paired bootstrap 95% CI over queries (10,000
  resamples), and per-query win/loss counts.
- Oracle P@10 (0.4605 measured) as the ceiling, not 1.0.

**Retrieval level (only if the full corpus is used).**

- Recall@100/1000 against the judged pool, and nDCG@10 on the full run. Do not
  compare within-pool numbers to full-corpus leaderboard numbers.

### 6.2 Splits

- **Development:** TREC-PM 2017 + 2018 (79 queries), for weights, prompts,
  thresholds and feature selection.
- **Test:** TREC-PM 2019 (38 queries), touched once.
- **Learned components:** leave-one-query-out inside development, never a
  random pair split.
- **LLM prompts:** select on development only; if 2019 must be used for
  prompt development, the 2019 number is no longer a test number.

### 6.3 Baselines that must appear in every table

1. Always eligible (random order): nDCG@10 0.131, P@10 0.040.
2. Shipped verdict order: 0.130 / 0.050.
3. Disease-only: 0.155 / 0.071.
4. Gene-only: 0.296 / 0.089.
5. Disease+gene: 0.384 / 0.152.
6. Oracle: 1.000 / 0.461.

A result that does not beat baseline 5 is not a ranking result; it is a
reimplementation of the entity matcher.

### 6.4 Statistics

- Paired bootstrap over queries for all query-level comparisons; report the CI
  and the win/loss count, not just the mean.
- Holm correction when comparing more than two systems on the same queries
  (Carterette 2012).
- For pair-level proportions, Wilson CIs; do not use accuracy on a 3.7% base
  rate.
- Report the number of queries and the number of grade-2 trials in every
  table. A table without them is not interpretable.

### 6.5 Success criteria

**P1 ranking claim (must all hold):**

- 2019 nDCG@10 ≥ 0.30 (floor; measured token baseline is 0.384).
- Paired Δ vs shipped verdict ≥ +0.15 with 95% CI excluding 0.
- P@10 ≥ 0.12.
- Direction holds on 2017 and 2018 (at least 2 of 3 collections).
- Filter-on ablation loses ≤1% of eligible trials and keeps exclusion
  precision ≥0.99.

**P3 eligibility claim (separate, criterion-level):**

- Accuracy ≥0.80 on a held-out criterion gold set, with per-class P/R.
- False-exclusion ≤2% on judged-eligible pairs.
- ECE ≤0.05 after calibration.
- Measured cost per 1,000 adjudications within the declared budget.

**What counts as failure:** a gain that exists only in-sample; a gain that
disappears when the two all-negative topics are included; a P@10 improvement
bought by losing >2% of eligible trials; an LLM result that cannot be
reproduced at the pinned model version.

### 6.6 What invalidates a claim

- Tuning on 2019 and reporting 2019.
- Comparing within-pool nDCG@10 to full-corpus TREC leaderboard numbers.
- Quoting P@10 without the oracle ceiling (0.461) and the 10 zero-positive
  queries.
- Quoting F1 without eligible loss and exclusion precision.
- Reporting a single run of a stochastic LLM without a pinned version, a
  cache and a seed/temperature statement.
- Calling the PM grades "eligibility" without the §1.4 caveat.

---

## 7. Measurement caveats and corrections

These are findings from this analysis that affect how the existing numbers
should be read. None require a code change to state; all require a docs change
to fix.

1. **Grade semantics (important).** `eligibility-trec-pm.md` maps grade 2 to
   "eligible" and grade 1 to "excluded". The official overview defines them as
   DR and PR topical relevance, with DR requiring disease exact/more specific,
   gene exact, and demographic match/not discussed. The 2-vs-1 table in the
   benchmark doc is DR vs PR, not eligible vs excluded. The safety-filter
   metrics are unaffected in direction (a DR trial is one a patient would want),
   but the *eligibility* interpretation is not supported by the qrels.
2. **38 of 40 topics.** The repo qrels contains 12,996 pairs over 38 query ids;
   the official 2019 set has 14,188 judgments over 40 topics. Topics 32 and 33
   are all-negative (826 judgments) and are absent. Mean query-level metrics
   are therefore ~5% relative higher than a 40-topic mean would be. Include
   them or state the basis.
3. **Two missing pairs.** `pairs.jsonl` has 12,994 of 12,996 qrels pairs; both
   misses are grade 0. Immaterial, but the harness should say so.
4. **Oracle candidate set.** All numbers here and in the benchmark doc are
   within the judged pool. They measure ranking, not retrieval. A product that
   ranks 306k trials also needs retrieval recall; the CT 2021 result (0.4349
   nDCG@10) is the relevant retrieval evidence, not the PM within-pool numbers.
5. **My tokenizer differs from the benchmark doc's.** The disease-gate numbers
   in §3.3 (condition-only F1 0.1229, loss 23.1%) are an independent
   re-implementation with a `[a-z0-9]+`, length≥3 tokenizer; the doc's 0.153 /
   31.6% stands as measured with its own tokenizer. The direction and the
   conclusion (no safe, selective hard gate) are the same.
6. **nDCG gain function.** My nDCG@10 uses gains 2^g−1, so grade 1 contributes
   gain 1. The official PM metric is infNDCG with graded 2/1/0. The two are
   not numerically interchangeable; all comparisons in this document are
   like-for-like within the same function.
7. **Tie policy.** Query-level numbers depend on how ties inside a verdict
   bucket are broken. I used a seeded random tie-break averaged over 40–80
   seeds for the ranker table, and alphabetical tie-break for the LOO
   experiment (because the model produces continuous scores). The same
   disease+gene scorer moves from 0.346 to 0.384 between those policies. Fix
   and declare one policy before publishing.
8. **Corpus size differs from the track's.** The harness fetched an
   `ir_datasets` snapshot with 306,238 trials; the 2019 track's corpus was
   241,006. Because the evaluation uses the judged trials as an oracle
   candidate set, the within-pool numbers are unaffected. A full-corpus
   retrieval run on the 306k snapshot is not comparable to the 2019
   leaderboard without re-pooling.

### How the new numbers were produced

Read-only scripts over the existing artifacts, run in the repo's venv:

- Load `qrels.tsv`, `queries.jsonl`, `pairs.jsonl`, `conditions.json`, and the
  8,567-record `docs.jsonl.zst` store.
- Per (query, trial): disease token overlap with the condition field and with
  title; gene symbol match in title / title+summary+eligibility; variant
  match; verdict, unknown count, violated count, suppression flag.
- Rank the judged pool per query, compute nDCG@10 (gains 2^g−1) and P@10
  (strict grade 2), average over seeds within a query, then average over the
  38 queries; CIs by bootstrap over queries.
- LOO: LightGBM `lambdarank`, 9 features, 120 rounds, 38 folds, 37 training
  queries per fold; in-sample fit on all 38 for the overfit upper bound.
- Power: paired SD of the per-query difference, n = (2.8·SD/Δ)² for 80% power,
  α=0.05 two-sided.

The scripts were ad hoc and are not committed (out of scope for this task). The
definitions above are sufficient to reproduce every number; the P0 harness
work should commit them as baselines.

---

## 8. References

All URLs were fetched or resolved on 2026-12-10/11. Numbers attributed to a
paper were read from the paper's page or from its abstract as returned by the
search.

1. Roberts K., Demner-Fushman D., Voorhees E. M., Hersh W. R. **Overview of the
   TREC 2019 Precision Medicine Track.** TREC 28, NIST, 2019.
   https://trec.nist.gov/pubs/trec28/papers/OVERVIEW.PM.pdf
   — grade definitions (§5.2), topic-information caveat, Table 3 (485 DR /
   1,700 PR / 11,637 NR among 14,188 clinical-trial judgments), Table 4 (13
   topics with zero DR), Table 6 (best infNDCG 0.6451, P@10 0.5947, R-prec
   0.4820).
2. Faessler E., Oleynik M., Hahn U. **JULIE Lab & Med Uni Graz @ TREC 2019
   Precision Medicine Track.** TREC 28, NIST, 2019.
   https://trec.nist.gov/pubs/trec28/papers/julie-mug.PM.pdf
   — weighted disease/gene query baseline; LETOR 2017/18 0.6243/0.5421;
   LETOR 2019 internal gold 0.2150/0.0553; 403 internally annotated trials.
3. Jin Q., Wang Z., Floudas C. S., et al. **Matching patients to clinical
   trials with large language models (TrialGPT).** *Nature Communications*
   15:9074, 2024. https://www.nature.com/articles/s41467-024-53081-z ;
   arXiv:2307.15051, https://arxiv.org/abs/2307.15051
   — 87.3% criterion accuracy (inclusion 89.9%, exclusion 85.9%, expert
   88.7–90.0%); nDCG@10 0.7275 / P@10 0.6699; BioLinkBERT baseline
   0.4797/0.4281; >90% retrieval recall with <6% of the collection; 183
   patients / >75,000 annotations; 42.6% screening-time reduction.
4. TrialGPT code, parsed data and criterion annotations.
   https://github.com/ncbi-nlp/TrialGPT ;
   https://huggingface.co/datasets/ncbi/TrialGPT-Criterion-Annotations
   — 1,015 public patient–criterion annotations used as the external
   criterion-level check.
5. Gupta S., Basu A., et al. **PRISM: Patient Records Interpretation for
   Semantic Clinical Trial Matching system using large language models.**
   *npj Digital Medicine* 7:305, 2024.
   https://www.nature.com/articles/s41746-024-01274-7
   — OncoLLM 63% vs GPT-3.5 53% criteria accuracy; top-3 65.3% vs 61.2%;
   NDCG 68% vs 62.6%; 98 ground-truth pairs expanded to 980; GPT-4 not
   evaluated for ranking because of the cost of 1,000 pairs.
6. Unlu O., et al. **Retrieval-Augmented Generation–Enabled GPT-4 for Clinical
   Trial Screening.** *NEJM AI* 1, 2024.
   https://ai.nejm.org/doi/10.1056/AIoa2400181 ;
   evaluation preprint https://pmc.ncbi.nlm.nih.gov/articles/PMC10871450/
   — RECTIFIER sensitivity 92.3% / specificity 93.9% on 13 eligibility
   questions; study staff 90.1% / 83.6%.
   And: Unlu O., et al. **Manual vs AI-Assisted Prescreening for Trial
   Eligibility Using Large Language Models — A Randomized Clinical Trial.**
   *JAMA* 333(12):1084–1087, 2025.
   https://pmc.ncbi.nlm.nih.gov/articles/PMC11833652/
   — 4,476 randomized; eligibility rate 20.4% vs 12.7%; subdistribution HR
   1.78; 35 vs 19 enrollments.
7. TREC Clinical Trials 2021 results (NIST TREC browser).
   https://pages.nist.gov/trec-browser/trec30/trials/results/
   — 113 runs; best nDCG@10 0.715; median 0.3417; mean 0.3386.
8. TREC 2021 track overview.
   https://trec.nist.gov/pubs/trec30/papers/Overview-2021.pdf
   — clinical-trials task description and metric definition.
9. Sakai T. **Topic Set Size Design.** *Information Retrieval Journal*
   19(3):256–283, 2016. https://link.springer.com/article/10.1007/s10791-015-9273-z
   — sample-size formulas for IR metrics; basis for the power table in §4.2.
10. Carterette B. **Multiple Testing in Statistical Analysis of Systems-Based
    Information Retrieval Experiments.** *ACM TOIS* 30(1):4, 2012.
    https://doi.org/10.1145/2094072.2094076
    — paired tests and multiplicity correction.
11. Survey on LLM-assisted clinical trial recruitment. arXiv:2506.15301, 2025.
    https://arxiv.org/abs/2506.15301
    — field reliance on proprietary models and weak evaluation benchmarks.
12. OMOP Common Data Model. https://ohdsi.github.io/CommonDataModel/
    — target schema for B5 concept normalization.
13. scispaCy. arXiv:1902.07669, 2019. https://arxiv.org/abs/1902.07669
    — biomedical NER/entity linking for the disease/gene normalization layer.
14. Project artifacts: `docs/benchmarks/eligibility-trec-pm.md`,
    `docs/benchmarks/trec-collections.md`, `docs/research/AUDIT.md` (debt #1),
    `docs/research/EXPANSION-CATALOG.md` (B1–B7), and the 2017/2018/2019
    qrels under `data/judged/trec/trec-pm-*/`.

---

## Appendix A — the four approaches at a glance

| Question | A: supervised LTR | B: LLM adjudicator | C: hard disease gate | D: hybrid (recommended) |
| --- | --- | --- | --- | --- |
| What it optimises | the 40 queries | criterion satisfaction | disease purity | relevance, then safety |
| Measured/projected nDCG@10 | 0.361 (LOO) | 0.25–0.45 (projection) | 0.155 | 0.384 measured; 0.42–0.50 projection |
| Cost / 1,000 pairs | ~$0 | $0.25–$138 (projection) | ~$0 | ~$0 + LLM on top-K |
| Latency / pair | <1 ms | 1–3 s single call | <1 ms | <1 ms + top-K |
| Biggest risk | overfit (0.31 gap) | cost, wrong target, unknown-heavy | loses 5–32% of eligible | ontology coverage |
| Evaluation | LOO by query | criterion gold set | pair P/R/F1 + eligible loss | 2017/18 dev, 2019 test |
| Verdict | reject as ranker | defer to P3 (criterion level) | feature, not filter | **adopt** |

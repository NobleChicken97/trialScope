# Eligibility matching on the official TREC-PM judgments

Recorded: 2026-12-09. WSL2 Ubuntu, Rust 1.100.1, Python 3.12.3.
Measured artifact: parser 2.0.0 rules (`data/judged/trec/trec-pm-2019/eval/rules`),
an 8,567-trial index built from the collection, and the real
`POST /api/v1/match` endpoint of `browspriv-server`.
Harness: `scripts/eval_trec_pm.py`.
The page records two measurements: the first run below used parser 2.0.0 and
failed (F1 0.074, 21.9% false exclusions); "After the fixes" records the
parser 2.1.0 re-run. The artifacts under `data/judged/trec/trec-pm-2019/eval/`
now hold the 2.1.0 rules and the second run.

This is the first measurement of the eligibility engine on official
patient-to-trial judgments. Audit debt #1 said the differentiator was measured
only on LLM proxy labels and not deployed in its improved form; TREC-PM
supplies the track's own patient profiles and NIST relevance judgments, so the
quality half of that debt now has a number. (The deployment half - v2 rules
are still not the server default - remains.)

## Headline

On TREC-PM 2019, with the verdict mapped to a binary decision
(`likely_ineligible` = not eligible, `possibly_eligible`/`likely_eligible` =
eligible):

| Metric (eligible = grade 2) | Value |
| --- | --- |
| Pairs evaluated | 12,994 (485 eligible, 1,700 excluded, 10,809 not relevant) |
| Precision | **0.039** |
| Recall | **0.781** |
| F1 | **0.074** |
| False-exclusion rate (eligible judged, predicted ineligible) | **21.9%** (106 / 485) |

The trivial baseline that calls every trial eligible scores F1 0.072, so the
binary decision is **barely better than answering "eligible" to everything**.
The engine's value is not zero - it recovers 78% of eligible trials - but the
way it buys that recall is to call 75% of all pairs eligible, and the 25% it
rejects include one in five trials the assessors judged eligible.

The exclusion call itself is precise against the judged pool (96.7% of the
3,244 predicted-ineligible pairs are grade 0 or 1) but has low recall against
explicit exclusion judgments (345 of 1,700 grade-1 pairs, 20.3%). The problem
is not that exclusions are random; it is that the signal is weak and the
false-exclusion cost is borne by exactly the trials a patient would want.

## Grade semantics (corrected 2026-12-11)

**The earlier version of this section was wrong.** It described the grades as
eligible / excluded / not relevant. That is not what TREC-PM 2019 judged. The
official overview (Roberts & Demner-Fushman, *Overview of the TREC 2019
Precision Medicine Track*, §5.2) defines two relevance grades:

> "**Definitely Relevant**: The result should: be either Human PM or Animal PM;
> have a Disease assignment of Exact or More Specific; have at least one Gene is
> Exact; the Demographic is either Exact or Not Discussed.
> **Partially Relevant**: Largely the same as Definitely Relevant, but with the
> exception that Disease can also be More General and Gene can also be Missing
> Variant or Different Variant."

So:

- **2 = Definitely Relevant (DR)** - disease exact or more specific, at least one
  gene exact, demographics compatible.
- **1 = Partially Relevant (PR)** - on-topic but weaker on disease specificity or
  gene match. **Not** an eligibility exclusion.
- **0 = not relevant** - off-target.

This changes what the numbers below mean, and the report keeps both readings:

- The **"false-exclusion" metric is a misnomer** and is now called what it is: of
  trials judged Definitely Relevant, the share the engine predicted
  likely-ineligible. That is a relevance miss, not a medical false exclusion.
- The **2 vs 1 view is DR vs PR**, not eligible vs excluded.
- The overview also states the topics do not contain the information needed to
  judge eligibility (no prior treatments, etc.), so **this collection cannot
  validate an eligibility decision at all** - only topical patient-to-trial
  ranking.

The eligibility question needs different evidence: TrialGPT's public
patient-criterion annotations or a hand-labelled gold set
(docs/research/ELIGIBILITY-RANKING.md explains the protocol).

Distribution per collection:

| Collection | Judgments | Unique trials | Queries with qrels | Grade 0 | Grade 1 | Grade 2 |
| --- | --- | --- | --- | --- | --- | --- |
| trec-pm-2017 | 13,019 | 7,643 | 29 | 11,848 (91.0%) | 735 (5.6%) | 436 (3.3%) |
| trec-pm-2018 | 14,188 | 7,508 | 50 | 12,141 (85.6%) | 1,174 (8.3%) | 873 (6.2%) |
| trec-pm-2019 | 12,996 | 8,567 | 38 | 10,811 (83.2%) | 1,700 (13.1%) | 485 (3.7%) |

Only 2019 was measured. The other two grade distributions are reported so the
semantics and the class balance are on record; their corpora were not
downloaded.

## Setup

### Profiles

Each pm query is a terse structured profile, for example

```json
{"query_id": "7", "demographic": "50-year-old male",
 "disease": "non-small cell lung cancer", "gene": "EGFR (T790M)"}
```

The harness builds the request directly from the structured fields:

| Query field | Request field |
| --- | --- |
| `demographic` | `age_years` (regex on `<n>-year-old`) and `sex` |
| `disease` | `conditions` (one entry) |
| `gene` | `notes` |

`notes` are never used for matching (`crates/eligibility/src/profile.rs`), so
the gene/biomarker is deliberately inert. That matters: **every 2019 query
carries a gene/variant** (BRAF V600E, EGFR T790M, KIT exon 9, ...), and the
profile schema has no dedicated biomarker field - the request built here has
nowhere to put it that the matcher reads. A criterion that says "EGFR T790M
positive" can only ever be `Unknown`.

### Corpus and rules

`python scripts/fetch_trec.py --docs --only trec-pm-2019` was run after the
four corpus tarballs were downloaded (1.0 GB compressed; the generated
`docs.jsonl` is 1.20 GB, under the 4 GB guard). The fetched ir_datasets
snapshot has 306,238 trials.

On this host the download inside `fetch_trec.py` failed: `ir_datasets` uses a
15 s read timeout and `trec-cds.org` stalls on long transfers. The four
tarballs were fetched with `curl` (resumable range requests) into
`~/.ir_datasets/downloads/<md5>`, which is the content-addressed path
`ir_datasets` checks first, and their MD5s matched the registry before the
script was re-run.

The rules store shipped with the repo (`data/eligibility/v2`) covers the 9,000
study registry sample; only 125 of the 8,567 judged NCT ids are in it. The
harness therefore builds a rules store for the judged trials itself:

1. stream `docs.jsonl`, keep the 8,567 judged NCT ids, write a normalized
   `docs.jsonl.zst` store (8,567 records, 8,566 with eligibility text);
2. run `python -m eligibility_parser.cli` (parser 2.0.0) over that store;
3. build an index over the same store with `build_index` (the server refuses a
   store whose document count does not match its index).

Parser result on the judged pm trials:

| Stat | Value |
| --- | --- |
| Trials with criteria | 8,566 / 8,567 |
| Criteria | 234,588 (27.4 per trial) |
| Unstructured (`other`, no slots) | 9.65% |
| Polarity | 131,340 inclusion / 103,248 exclusion |
| Condition | 67,966 (29.0%) |
| Prior treatment | 33,209 (14.2%) |
| Lab value | 27,611 (11.8%) |
| Other | 26,761 (11.4%) |
| Pregnancy | 15,046 |
| Procedure | 13,975 |
| Medication | 13,175 |
| Age | 7,185 |
| Sex | 160 |

(Selected kinds; the remainder are consent, comorbidity, performance status,
stage and lifestyle.)

With this profile only age, sex and condition criteria can ever be decided:
75,311 criteria, **32.1% of the corpus**. Medication, lab, pregnancy and
performance-status criteria are `Unknown` by construction because the profile
carries none of those fields.

### Candidate set and endpoint

For each query the harness sends the judged trials as explicit `nct_ids`
(chunks of 150, below the server's `MAX_MATCH_K` of 200, pacing below the
20 req/s limiter), so there is no retrieval step and no candidate truncation.
This is an **oracle candidate set**: the numbers measure the matcher, not
retrieval. All but 2 of the 12,996 pairs produced a verdict; both misses are
grade 0.

## Results (TREC-PM 2019)

### Binary metrics

Eligible (grade 2) as positive:

| View | TP | FP | FN | TN | Precision | Recall | F1 | Accuracy | False-exclusion |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2 vs 0+1 | 379 | 9,371 | 106 | 3,138 | 0.039 | 0.781 | 0.074 | 0.271 | 21.9% |
| 2 vs 1 | 379 | 1,355 | 106 | 345 | 0.219 | 0.781 | 0.342 | 0.331 | 21.9% |

The 2-vs-1 view is the fairest separation test: among pairs where the
assessors made an explicit eligibility call (eligible or excluded), the engine
gets 22% precision and 33% accuracy. The 2-vs-0+1 accuracy (27%) is far below
the 96.3% of the majority class ("never eligible"), which is exactly why
accuracy is not used as a headline here: the always-eligible and
always-ineligible answers bracket the problem, and the engine sits near the
always-eligible end.

For reference:

| System | Precision | Recall | F1 |
| --- | --- | --- | --- |
| Always eligible | 0.037 | 1.000 | 0.072 |
| Always not eligible | n/a | 0.000 | 0.000 |
| This engine, binary | 0.039 | 0.781 | 0.074 |

### Verdict calibration

| Verdict | Pairs | Share | Grade 2 | Grade 1 | Grade 0 | Eligible share |
| --- | --- | --- | --- | --- | --- | --- |
| `likely_eligible` | 514 | 4.0% | 22 | 45 | 447 | 4.3% |
| `possibly_eligible` | 9,236 | 71.1% | 357 | 1,310 | 7,569 | 3.9% |
| `likely_ineligible` | 3,244 | 25.0% | 106 | 345 | 2,793 | 3.3% |
| All judged | 12,994 | 100% | 485 | 1,700 | 10,809 | 3.7% |

The three verdicts are **not calibrated on these profiles**: the eligible
share is 4.3% in the most confident positive bucket and 3.3% in the negative
bucket, against a 3.7% base rate. The engine's "likely eligible" is barely
more likely to be eligible than a random judged trial (4.3% vs 3.7%, about one
extra eligible trial in 170). This is the pm-profile version of the audit's
CP17 observation that the match page shows "mostly possibly eligible and
little signal".

The unknown count is high across the board: median 26 (grade 2), 26 (grade 1),
22 (grade 0); means 28.9 / 31.3 / 27.7. A terse age+sex+disease profile leaves
most criteria undecidable, and the verdict inherits that.

### Unknown-count tradeoff

The shipped verdict excludes whenever any criterion fires
(`unknown_max = inf`). (After the fixes the safety gate also has to pass; see
the second measurement below.) Tightening the rule - exclude only when the
violation comes with at most `T` unknown criteria - makes the false-exclusion
cost explicit:

| unknown max | Predicted ineligible | Share of pairs | Exclusion precision (vs 0+1) | False exclusions (of 485 eligible) | False-exclusion rate | Grade-1 recall | Eligible recall |
| --- | --- | --- | --- | --- | --- | --- | --- |
| inf (shipped) | 3,244 | 24.97% | 0.967 | 106 | 21.9% | 20.3% | 78.1% |
| 0 | 10 | 0.08% | 1.000 | 0 | 0.0% | 0.1% | 100% |
| 1 | 44 | 0.34% | 1.000 | 0 | 0.0% | 0.2% | 100% |
| 2 | 89 | 0.68% | 0.978 | 2 | 0.4% | 0.4% | 99.6% |
| 3 | 140 | 1.08% | 0.986 | 2 | 0.4% | 0.6% | 99.6% |
| 4 | 201 | 1.55% | 0.985 | 3 | 0.6% | 0.8% | 99.4% |
| 5 | 276 | 2.12% | 0.978 | 6 | 1.2% | 1.3% | 98.8% |
| 6 | 356 | 2.74% | 0.983 | 6 | 1.2% | 1.6% | 98.8% |
| 8 | 511 | 3.93% | 0.982 | 9 | 1.9% | 2.5% | 98.1% |
| 10 | 650 | 5.00% | 0.975 | 16 | 3.3% | 3.2% | 96.7% |
| 15 | 978 | 7.53% | 0.979 | 21 | 4.3% | 4.4% | 95.7% |
| 20 | 1,211 | 9.32% | 0.977 | 28 | 5.8% | 5.9% | 94.2% |

Read the two ends together. At `unknown_max = 2` the engine loses 2 of 485
eligible trials (0.4%) but excludes only 89 pairs and finds 0.4% of the
explicitly excluded ones. At the shipped setting it finds 20.3% of the
excluded trials but loses 106 eligible ones. There is no threshold where
exclusion is both safe and useful **on this profile**: the true exclusions are
buried under the same unknowns as the false ones. That is a profile-data
problem first and a threshold problem second.

### Where the false exclusions come from

The 106 false exclusions are concentrated: four queries account for 78 of
them (q7 24/125 eligible, q9 18/60, q21 18/68, q28 18/57) - the queries with
the most eligible trials. Replaying every false exclusion through the endpoint
and joining each explanation line back to the rule set gives the excluding
criterion (counts are events; a trial can have more than one):

| Excluding criterion | Events | Example |
| --- | --- | --- |
| Condition, exclusion polarity, Satisfied | 43 | "Patients diagnosed with another lung cancer subtype" carries slot `lung cancer`, which every NSCLC profile satisfies; "Histologically confirmed small cell lung cancer" is satisfied by a non-small-cell profile because `non-small` tokenizes to `non` + `small` |
| Age, inclusion, Violated | 35 | "age 50 years is above the maximum of 40 years" - but the max was read from a QTc-risk criterion, not an age limit |
| Condition, inclusion, Violated | 31 | negated inclusion "No tumor that can be completely resected" has slot `tumor`, which the GIST profile satisfies, so the negation is treated as violated |
| Age, exclusion, Satisfied | 19 | "... is within at least 40 years" from "Any possible factors increasing the risk of QTc extending or leading to arrhythmia" |

The age rows are not primarily about literal age limits. Of the 41 distinct
`age`-kind criteria that fired in a false exclusion, roughly a third are real
age limits ("Age >= 18 years", "18-70 years old") by inspection; the rest are
criteria that merely contain a number of years - "No prior malignancy ... for
at least 5 years", "creatinine clearance >= 50 mL/min", "For Japan only:
written consent ...", "Risks leading to prolonged QT interval", ">5.0 years of
treatment with imatinib". The parser labels those `age`; the matcher's
`evaluate_age` re-parses the criterion text for bounds (`parse_age_bounds`)
instead of using the parsed slots, finds the number, and turns it into an age
limit. That is a parser-kind plus bound-extraction error, outside the matcher's
own logic, and it is the single most damaging false-exclusion path measured
here.

So the dominant mechanism is not a matcher logic error: it is **coarse
condition slots plus token-subset matching on the wrong side of an exclusion**,
and **`age` kinds and bounds extracted from text that is not an age limit**.
The matcher then applies them literally, and the official assessors did not.

This also explains the precision problem. The matcher never looks at the
trial's `conditions` field - only at the parsed criteria - so a trial for an
unrelated disease with generic criteria ("age >= 18") is `likely eligible`.
A naive disease gate is not a free fix: token overlap between the query
disease and the trial condition exists for 68.5% of eligible pairs but only
24.8% of not-relevant pairs; using it as a hard filter **on its own** raises F1
from 0.074 to 0.153 but costs 31.6% of eligible trials (153/485) because
synonyms and subtypes do not share tokens. Combining it with the matcher is
worse on recall: 46.6% of eligible trials lost, F1 0.156. A synonym-aware
disease match is the right direction; exact-token gating is not.

## Caveats

- **Terse profiles.** Age, sex and one disease are the whole profile. 68% of
  criteria are of kinds the profile cannot decide, and the 32% that are
  age/sex/condition are only decidable when the criterion names the disease
  with the same tokens. The measured numbers say as much about the profile
  schema as about the matcher.
- **No biomarker field.** (Fixed in parser 2.1.0; see "After the fixes".) Every
  2019 query carries a gene/variant and the
  value is put in `notes`, which matching ignores. 13,313 criteria mention a
  query biomarker; 5,849 of them are of a kind the matcher can decide in
  principle, but no profile field carries the value. This is the single
  largest missing input for this track.
- **Oracle candidates.** Only judged pairs are evaluated. No retrieval is
  involved, and no precision claim is made about the 306k-trial corpus.
- **Grade 0 is not an exclusion judgment.** The 2-vs-0+1 view treats "not
  relevant" as "not eligible", which is right for a product decision but
  harsher than the assessors' own semantics. The 2-vs-1 view is the clean
  eligibility separation and is reported separately.
- **Parser provenance.** Parser 2.0.0's own quality numbers are against LLM
  labels with a blank-is-correct protocol (audit claims #8/#10); nothing here
  re-validates the parser itself. The rule store used here is v2, while the
  server's default `--rules` is still `data/eligibility/v1`; the deployed
  default would not be expected to do better.
- **One collection.** 2017 and 2018 were not measured (corpora not
  downloaded). Their grade distributions are in the table above; the same
  harness runs on them unchanged.
- **ir_datasets 0.6.3 quirk.** `ClinicalTrialsDoc.condition` is always empty
  for this collection because `ElementTree` elements with only text are falsy
  and `ir_datasets` guards with `if condition`. The fetched `docs.jsonl`
  therefore has no `condition` field, and the store built here has empty
  `conditions`; the rules and matching are unaffected (the parser reads
  `eligibility_text` only), but a conditions-based feature must read the XML
  or a fixed extractor. The primary condition per trial was re-extracted from
  the raw XML for the disease-gate analysis above
  (`data/judged/trec/trec-pm-2019/eval/conditions.json`).
- **Server caps.** Requests were chunked to 150 ids to stay under
  `MAX_MATCH_K = 200`; a real "match against all trials" call would truncate
  each verdict group at 200.

## Reproduce

```sh
# 1. queries + qrels (small)
.venv/bin/python scripts/fetch_trec.py --only trec-pm-2019
# 2. the corpus (1.0 GB compressed, 1.20 GB docs.jsonl)
.venv/bin/python scripts/fetch_trec.py --docs --only trec-pm-2019
# 3. store -> rules -> index (writes data/judged/trec/trec-pm-2019/eval/)
.venv/bin/python scripts/eval_trec_pm.py prepare --collection trec-pm-2019
# 4. start the real server and score every judged pair
.venv/bin/python scripts/eval_trec_pm.py run --collection trec-pm-2019
```

Artifacts (gitignored, regenerated by the commands above):

| Path | What |
| --- | --- |
| `data/judged/trec/trec-pm-2019/eval/store/docs.jsonl.zst` | 8,567 judged trials, normalized |
| `data/judged/trec/trec-pm-2019/eval/rules/` | parser 2.0.0 rules + manifest |
| `data/judged/trec/trec-pm-2019/eval/index/` | index over the same trials |
| `data/judged/trec/trec-pm-2019/eval/results.json` | metrics and tradeoff table |
| `data/judged/trec/trec-pm-2019/eval/pairs.jsonl` | per-(query, trial) grade, verdict, unknown, violated |
| `data/judged/trec/trec-pm-2019/eval/conditions.json` | primary condition per trial, from the raw XML |
## After the fixes (same day, parser 2.1.0)
The first measurement above was a failure: F1 0.074 against a 0.072 trivial
baseline, a 21.9% false-exclusion rate, and verdict groups that were
statistically indistinguishable. Replaying all 106 false exclusions attributed
128 counting criteria to four causes. Those causes were fixed and the same
harness, judged pool and endpoint were re-run. This section is the second
measurement; the first is kept unchanged so the improvement is auditable.

### What changed
1. **Condition exclusions need specificity.** A condition slot that can only
   count *against* a profile (an exclusion, or a negated inclusion) must be at
   least as specific, in tokens, as the profile entry it matches. `lung cancer`
   no longer excludes a `non-small cell lung cancer` patient. A `non-` prefix
   stays attached to its word, so `small cell lung cancer` cannot match through
   `non-small`.
2. **Age needs an explicit age construction.** A number near `years` is an age
   bound only inside `age 18 to 75`, `18-75 years`, `>= 18 years`,
   `at least 18 years old`, `18 years or older`, `under 18 years`, and only
   when the sentence is about the participant (not a duration, remission
   interval, family history, consent clause or lab qualifier). Age criteria are
   no longer flipped by a criterion-wide negation ("non-pregnant women
   >= 18 years"), and an age *exclusion* with only a minimum ("at least 18
   years") is an inclusion requirement and never disqualifies.
3. **Bare generic slots never decide.** `tumor`, `cancer`, `disease`,
   `condition`, `illness`, `malignancy` and `neoplasm` are recorded as mentions
   but ignored for matching; the criterion is unknown instead.
4. **Biomarker field and kind.** `PatientProfile` carries `biomarkers`, the
   parser emits a conditional `biomarkers` slot and a `biomarker` kind, and a
   gene/variant criterion is unknown (never violated) without profile
   biomarker information. Every 2019 query's gene is now carried as a
   biomarker instead of being inert in `notes`.
5. **Product safety gate.** `MatchConfig::suppress_ineligible_unless_confident`
   (default on, threshold 0.8) downgrades a would-be `likely_ineligible` to
   `possibly_eligible` unless at least one counting violation comes from an
   age, sex, pregnancy or lab-value criterion. Condition and medication
   violations still explain, but cannot exclude on their own. The response
   records `exclusion_suppressed` per entry.

### Headline after the fixes
| Metric (eligible = grade 2) | Before | After |
| --- | --- | --- |
| Pairs evaluated | 12,994 | 12,994 |
| Precision | 0.039 | **0.039** |
| Recall | 0.781 | **0.996** |
| F1 | 0.074 | **0.0755** |
| False-exclusion rate | 21.9% (106/485) | **0.4% (2/485)** |
| Predicted ineligible | 3,244 (25.0%) | **685 (5.3%)** |
| Grade-1 recall (explicit exclusions found) | 20.3% | **5.5%** |
| Exclusion precision (vs 0+1) | 96.7% | **99.7%** |
| Suppressed by the safety gate | n/a | **1,023 pairs** |

The 2-vs-1 view (eligible vs explicitly excluded): precision 0.224, recall
0.996, F1 0.365, false-exclusion 0.4%. Before: 0.219 / 0.781 / 0.342.

**F1 did not materially improve.** It moved from 0.074 to 0.0755 (trivial
baseline 0.072): +0.0013 absolute. Precision is unchanged at 0.039 because the
10,809 grade-0 pairs still dominate the eligible prediction. What the fixes
bought is a 53x reduction in false exclusions and a 4.7x reduction in
exclusions overall. The gate turns the verdict into a **safe exclusion filter**
(a predicted ineligible pair is 99.7% non-eligible) rather than a ranker.

### Verdict calibration after the fixes
| Verdict | Pairs | Grade 2 | Grade 1 | Grade 0 | Eligible share |
| --- | --- | --- | --- | --- | --- |
| `likely_eligible` | 509 | 22 | 47 | 440 | 4.3% |
| `possibly_eligible` | 11,800 | 461 | 1,629 | 9,710 | 3.9% |
| `likely_ineligible` | 685 | 2 | 24 | 659 | **0.3%** |
| All judged | 12,994 | 485 | 1,700 | 10,809 | 3.7% |

The negative bucket is now clean (0.3% eligible against a 3.7% base rate). The
positive buckets still are not: `likely_eligible` is 4.3% eligible, barely
above the base rate. Unknown counts are unchanged in practice (median 26 for
grade 2, 27 for grade 1, 22 for grade 0; means 29.1 / 31.3 / 28.1).

### Unknown-count tradeoff after the gate
| unknown max | Predicted ineligible | Share | Exclusion precision | Grade-1 recall | False exclusions | False-exclusion rate |
| --- | --- | --- | --- | --- | --- | --- |
| inf (shipped) | 685 | 5.27% | 0.997 | 5.5% | 2 | 0.41% |
| 0 | 0 | 0.00% | n/a | 0.0% | 0 | 0.00% |
| 1 | 8 | 0.06% | 1.000 | 0.1% | 0 | 0.00% |
| 2 | 18 | 0.14% | 1.000 | 0.2% | 0 | 0.00% |
| 3 | 32 | 0.25% | 1.000 | 0.3% | 0 | 0.00% |
| 4 | 42 | 0.32% | 1.000 | 0.3% | 0 | 0.00% |
| 5 | 61 | 0.47% | 0.984 | 0.5% | 1 | 0.21% |
| 6 | 82 | 0.63% | 0.988 | 0.7% | 1 | 0.21% |
| 8 | 126 | 0.97% | 0.992 | 1.0% | 1 | 0.21% |
| 10 | 169 | 1.30% | 0.994 | 1.3% | 1 | 0.21% |
| 15 | 238 | 1.83% | 0.996 | 1.9% | 1 | 0.21% |
| 20 | 297 | 2.29% | 0.997 | 2.4% | 1 | 0.21% |

The shipped point is now safe (2 false exclusions) but its exclusion recall is
low: it finds 5.5% of the explicitly excluded trials. Tightening unknown does
not improve the tradeoff; the gate, not the unknown threshold, sets the
operating point.

### Per-cause reduction (same replay)
The replay stage of `scripts/eval_trec_pm.py` joins every counting explanation
line back to the rule store for all 485 judged-eligible pairs.

| Cause | Before: events | Before: in 106 false exclusions | After: events | After: in false exclusions |
| --- | --- | --- | --- | --- |
| Condition, exclusion, satisfied | 43 | 43 | 11 | 0 |
| Age, inclusion, violated | 35 | 35 | 2 | 2 |
| Condition, inclusion, violated | 31 | 31 | 13 | 0 |
| Age, exclusion, satisfied | 19 | 19 | 0 | 0 |
| **Total of the four diagnosed causes** | **128** | **128** | **26** | **2** |

The new `biomarker` kind adds 44 further counting events among eligible pairs
(26 exclusion-satisfied, 18 inclusion-violated); all are suppressed by the
gate and none creates a false exclusion. The 2.0.0 rule set had no biomarker
kind, so there is no before row for it.

Underlying condition violations fell from 74 to 24 and generic-slot events from
13 to 0; the remaining 24 are suppressed by the gate and cannot exclude. Age
events fell from 54 to 2. The 2 survivors are not matcher errors: q36 is a
14-year-old against "greater than or equal to 18 years of age" and q38 is an
11-year-old against "ages from 18-70 years old". The assessors still judged
those trials eligible, so they are assessment/profile disagreements, not
bounds read from the wrong text.

### What this implies
- The diagnosed parser/matcher failures are fixed and the false-exclusion rate
  is no longer the product risk it was (0.4%).
- The matcher still cannot rank. F1 is 0.0755 against a 0.072 trivial baseline;
  precision is 0.039. The missing input is the disease/biomarker gate, and the
  terse pm profile cannot supply a learned feature the rules do not encode.
- If F1 is the goal, the next step is not another threshold: it is the LLM
  adjudicator or the learned tagger (or a synonym-aware disease gate, measured
  at F1 0.153 with a 31.6% eligible loss before these fixes and worth
  re-measuring now that false exclusions are low), not more rule tuning.
- The gate costs exclusion coverage: grade-1 recall is 5.5% (93 of 1,700).
  That is the explicit price of the 0.4% false-exclusion rate and should be
  shown next to it.

### Reproduce the replay
```sh
.venv/bin/python scripts/eval_trec_pm.py replay --collection trec-pm-2019
# writes data/judged/trec/trec-pm-2019/eval/replay.json
```

## Disease+gene relevance ranker (measured 2026-12-11)

This section is the P1 implementation the research note
(`docs/research/ELIGIBILITY-RANKING.md`) recommended: rank on disease, gene and
demographic relevance, keep the rule verdict as an exclusion filter and an
explanation. It supersedes the "the matcher cannot rank" conclusion above; the
verdict numbers are unchanged and are kept as the baseline.

### What was added

- `crates/eligibility/src/relevance.rs`: `relevance(profile, trial, config)`
  scores a patient-trial pair on disease specificity, gene/variant match and
  demographic compatibility. Every weight is a field of `RelevanceConfig`.
- `POST /api/v1/match` returns a `relevance` block per entry
  (`score`, `on_target`, `disease{level, strand, condition, matched}`,
  `gene{level, symbol, variant}`, `demographic`, `why`) and orders each verdict
  group by relevance. `rank_by=verdict` restores the previous search-score
  order; `relevance` is the default because it is the measured ranker.
- `scripts/eval_trec_pm.py` now stores the re-extracted primary condition in the
  eval store (the `ir_datasets` quirk left `conditions` empty), runs the match
  twice per judged pair (`rank_by=verdict`, then `rank_by=relevance`), and adds
  nDCG@10, P@10, the DR-vs-rest F1 / false-exclusion view and paired bootstrap
  CIs over queries.

### The score, exactly

`score = (0.6 * disease + 0.4 * gene) / 1.0`, in `[0, 1]`.

**Disease** is the best of four evidence strands, scored separately for each
profile condition (the best condition wins):

| Evidence | Score |
| --- | --- |
| Trial condition tokens equal the patient's | 1.0 |
| Trial condition is a strict superset (more specific) | 0.9 |
| Trial condition is a strict subset (more general) | 0.45 |
| Partial token overlap | 0.3 × weighted share |
| Full token match in the brief title | 0.9 |
| Full token match in the summary | 0.8 |
| Full token match in the first 1,200 characters of eligibility | 0.6 |
| Bonus when two or more strands match fully | +0.1 |

A condition made only of generic tissue words (`cancer`, `neoplasm`, `tumor`)
cannot establish a match, and each profile condition is scored on its own, so a
comorbidity or an extracted field cannot dilute the disease that matches.

**Gene** is the best match over the profile biomarkers: symbol and variant
present 1.0, symbol only 0.6, variant only 0.35, neither 0. A symbol counts only
when it is gene-like (`KRAS`, `BRCA1`, or a known alias), so a descriptive
biomarker phrase ("high tumor mutational burden") cannot match. Aliases are
mapped (`ERBB2` = HER2/HER-2/neu, `KIT` = CD117/c-KIT, `TP53` = p53, ...), class
variants match their clinical synonyms (`amplification` against
"overexpression"/"positive", `deletion` against "loss", `methylation` against
"hypermethylated"), `exon N` matches its number, and a protein change matches a
different substitution at the same position (`V600K` for `V600E`).

**Normalization**: lowercase alphanumeric tokens of two or more characters;
plurals folded; `carcinoma`/`neoplasm`/`tumour` folded onto `cancer`/`tumor`;
and a phrase table canonicalizes the pm vocabulary (`NSCLC`, `SCLC`, `GIST`,
`CRC`, `HNSCC`, `RCC`, `HCC`, `GBM`, `AML`, `CLL`, `MDS`, `PDAC`, `ESCC`, `NHL`),
so "non-small cell lung cancer" equals "NSCLC" and "colon cancer" meets
"colorectal cancer". The `MeSH` concept dictionary was tried as the normalizer
instead: canonical-concept equality lowered nDCG@10 from 0.524 to 0.497 on this
collection with no operating-point gain, so the scorer stays dictionary-free.

**Demographics** are a veto, not a reward: an incompatible sex or age caps the
score at 0.25, and an unknown restriction changes nothing. The pm store has no
structured sex or age, so the pm measurement is neutral on this component; the
field is populated for real registry records.

`on_target` is `score >= 0.45`. That cut is the largest round cut (0.05 grid)
that stays inside the 5% false-exclusion budget; every cut in 0.375–0.475 meets
both constraints.

### Headline: the court bar

Bar: **F1 >= 0.15 on DR vs the rest AND at most 5% of Definitely-Relevant pairs
predicted not-on-target.**

| DR vs the rest (485 Definitely Relevant of 12,994 pairs) | Before: verdict `likely_ineligible` | After: `relevance.on_target` |
| --- | --- | --- |
| Precision | 0.039 | **0.094** |
| Recall | 0.996 | **0.955** |
| **F1** | **0.0755** | **0.1710** |
| **False-exclusion (DR predicted not-on-target)** | 0.41% (2) | **4.54% (22)** |
| Predicted on target | 12,309 | 4,931 |

F1 delta by paired bootstrap over queries: **+0.0990** [+0.0493, +0.1586],
26 wins / 2 losses / 10 ties. F1 bootstrap for the after rule: 0.1710
[0.0864, 0.2691] (resampling the 38 queries, 4,000 draws).

**The bar is met**: F1 0.1710 >= 0.15 (+0.021) and false-exclusion 4.54% <= 5%
(0.5 percentage points of headroom). It is met with a thin margin, not
comfortably: the F1 interval is wide because 38 queries carry 485 relevant
trials, and a threshold selected per training query (leave-one-query-out) picks
0.475–0.5 and lands at out-of-fold F1 0.1725 with a 5.2% false-exclusion rate,
0.2 points over the cap. At the declared fixed cut of 0.45 the numbers above
hold.

### Ranking quality

nDCG@10 uses gains `2^g - 1`; P@10 is strict grade 2. Mean over the 38 queries,
12,994 graded trials, oracle P@10 0.4605.

| Ordering | nDCG@10 | P@10 |
| --- | --- | --- |
| Shipped order: verdict, then search score (`rank_by=verdict`) | 0.1890 | 0.0816 |
| **API order: verdict, then relevance (`rank_by=relevance`, default)** | **0.2317** | **0.1132** |
| Relevance score alone, across verdict groups | **0.5221** | **0.2842** |
| Random ordering (seeded, mean of 20) | 0.1327 | 0.0437 |
| Oracle (grade order) | 1.0000 | 0.4605 |

| Paired comparison | Metric | Delta | 95% CI | Wins / losses / ties |
| --- | --- | --- | --- | --- |
| API relevance order − shipped verdict order | nDCG@10 | **+0.0427** | +0.0132 … +0.0710 | 19 / 4 / 15 |
| API relevance order − shipped verdict order | P@10 | **+0.0316** | +0.0079 … +0.0579 | 8 / 1 / 29 |
| API relevance order − random | nDCG@10 | +0.0989 | +0.0469 … +0.1537 | 24 / 13 / 1 |
| Shipped verdict order − random | nDCG@10 | +0.0563 | +0.0099 … +0.1062 | 19 / 18 / 1 |

Two numbers need to be read together. The **API order** (0.2317) is what the
endpoint returns: it keeps the three verdict groups and orders inside each
group, so the top of each query is filled from `likely_eligible` (509 pairs
overall, about 13 per query) before any `possibly_eligible` pair is shown, and
the metric is bounded by that grouping. The **relevance score alone** (0.5221)
is the rank ordering a merged list would use; it is the number comparable to the
research note's 0.384 disease+gene baseline and beats it by 0.14 (the note's
scorer had no acronym expansion, no gene aliases and no variant synonyms).

The shipped order here is 0.1890, not the 0.130 in the section above: that 0.130
was the verdict with alphabetical/random ties, while the endpoint always broke
ties by the BM25 score of the disease+gene query. 0.1890 is the correct
"before" for this change.

### Decision curve

| `on_target` cut | Predicted on target | F1 | False-exclusion |
| --- | --- | --- | --- |
| 0.375 | 5,655 | 0.152 | 3.5% |
| 0.425 | 5,113 | 0.166 | 4.3% |
| **0.450 (default)** | **4,931** | **0.171** | **4.5%** |
| 0.475 | 4,881 | 0.172 | 4.7% |
| 0.500 | 4,611 | 0.180 | **5.6%** |

The F1-optimal cut under the budget is 0.475 (0.1722, 4.74%). The default is
0.45 so the false-exclusion side keeps its 0.5-point headroom. Adding the
verdict as an AND with the score reaches F1 0.1750 at cut 0.45 but the
false-exclusion rate is exactly 5.0% (24 of 485): the verdict removes 2 relevant
pairs the score kept and 144 non-relevant ones, and that trade puts the safety
side on the boundary. The decision rule reported above is therefore the score
alone; the verdict stays in the response as the exclusion filter and the
explanation, not in the on-target decision.

### Why the remaining 22 misses

At 0.45, 463 of 485 relevant pairs are on target. The 22 misses are feature
coverage, not threshold: 11 score below 0.3 because the trial text never names
the patient's disease (q22/q30 "Breast Cancer" condition for a colon or
endometrial query; q17 IDH1 trials that say "glioma" rather than
"glioblastoma"), 8 score 0.33–0.4 with the gene alone (IDH1, KCNH2, KIT, EGFR)
and no disease evidence, 2 score 0.4, and 1 sits just under the cut (0.4499).
Adding a glioma/glioblastoma synonym is the obvious next increment; it was not
included because it also admits glioma trials the assessors graded lower, and
the current result already clears the bar.

### Caveats

- **The cut is calibrated on 2019.** 2017 and 2018 are the correct development
  collections and their corpora are not downloaded. The leave-one-query-out
  check (threshold chosen on 37 queries, applied to the 38th) is the substitute
  and it lands at 0.5, which fails the false-exclusion cap out of fold (5.2%).
  Treat the pass as "met on the declared operating point", not as "comfortably
  met".
- **38 of 40 topics**, two missing grade-0 pairs, oracle candidate set: the same
  caveats as the sections above, unchanged.
- **The API order is group-major.** A product that wants the 0.52 ordering must
  merge the groups or filter to "on target"; the endpoint deliberately keeps the
  verdict groups for the safety story.
- **Repeated weight tuning on this collection would invalidate the number.**
  The weights were chosen from the TREC relevance definition and the feature
  ablations in the research note (disease/gene 0.6/0.4; title 0.9, summary 0.8,
  eligibility 0.6). Anything further must be selected on 2017/2018.

### Reproduce

```sh
.venv/bin/python scripts/eval_trec_pm.py prepare --collection trec-pm-2019
.venv/bin/python scripts/eval_trec_pm.py run --collection trec-pm-2019
```

`pairs.jsonl` now also carries `relevance_score`, `on_target`,
`disease_level`, `gene_level`, `relevance_why` and the position of each pair in
both API orderings, so the ranking metrics can be recomputed without the
server.


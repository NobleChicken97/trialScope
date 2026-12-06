# CP14-16 LLM annotator pass over the eligibility labeling export

> **These labels were produced by an LLM annotator following the protocol, not by a human. The pre-registered gate requires hand labels; treat these numbers as a proxy until a human spot-check upgrades them.**

Annotator: `llm-annotator-v1` (SubQ Savant). Date: 2026-12-06.

## What was done

- All 858 criteria from 75 trials in `data/labeling/v1/export.csv` were annotated
  independently from the criterion text only, following `data/labeling/v1/README.md`:
  `label_kind` (or a `split` / `merge_prev` / `merge_next` directive),
  `label_polarity`, `label_negated` and a full `label_slots_json`
  (`conditions`, `drugs`, `lab`, `time_window`). The parser columns were not
  consulted; they were only copied through to the output CSV.
- Slots were written as complete overrides, so the gold value is the annotator's
  value on every row. Conditions/drugs are the text's own names lowercased; lab
  checks carry name, comparator, numeric threshold and the unit as written.
- Negation means the criterion asserts the absence/prohibition of the named
  content ("no X", "without X", "negative for X", "non-X", "never X"); inability
  or unwillingness wording ("unable to consent") is not counted as negation.
- 38 rows were judged to be segmentation errors: 8 `split` (a row holding two or
  more criteria) and 30 `merge_prev`/`merge_next` (section headers, list
  headings, sentences cut mid-way).
- Output: `data/labeling/v1/export_llm.csv`, imported with
  `labeling.import_labels` and scored with `labeling.evaluate`
  (`report.md` / `report.json`).

## Headline numbers (this annotator's labels only)

| metric | value |
|---|---|
| Criterion-type macro F1 | **0.617** |
| Criterion-type accuracy | 56.0% (459/820 scored rows) |
| Conditions P / R | 0.543 / 0.090 |
| Drugs P / R | 0.875 / 0.103 |
| Lab P / R | 0.250 / 0.057 |
| Time window P / R | 0.968 / 0.682 |
| Negation accuracy | **91.4%** (784/858) |
| Segmentation accuracy | 95.6% (820/858) |
| Calibration ECE | 0.228 |

Slot exact-match is deliberately strict: names must match after casefolding,
and a lab matches only when name, comparator, threshold and unit all match.
The low condition/lab recall is dominated by vocabulary and granularity
differences (see patterns 3 and 10), not by missing extraction alone.

## Per-kind table

| kind | precision | recall | F1 | support |
|---|---:|---:|---:|---:|
| age | 0.971 | 0.708 | 0.819 | 48 |
| comorbidity | 0.560 | 0.583 | 0.571 | 24 |
| condition | 0.930 | 0.375 | 0.535 | 285 |
| consent | 0.976 | 0.533 | 0.690 | 75 |
| lab_value | 0.857 | 0.632 | 0.727 | 38 |
| lifestyle | 0.870 | 0.714 | 0.784 | 28 |
| medication | 0.590 | 0.548 | 0.568 | 42 |
| other | 0.273 | 0.897 | 0.419 | 116 |
| performance_status | 1.000 | 1.000 | 1.000 | 7 |
| pregnancy | 0.860 | 0.925 | 0.892 | 40 |
| prior_treatment | 0.659 | 0.475 | 0.552 | 61 |
| procedure | 0.486 | 0.354 | 0.410 | 48 |
| sex | 0.000 | 0.000 | 0.000 | 3 |
| stage | 0.750 | 0.600 | 0.667 | 5 |

Macro F1 averages over the 14 supported kinds; `performance_status` and
`pregnancy` are the parser's strengths, `sex`, `procedure` and `condition`
its weakest.

## The 10 worst error patterns

Ranked by rows or slot items affected (gold = annotator, predicted = parser):

1. **condition → other (138 rows).** The parser falls back to `other` whenever
   its condition regex/vocabulary does not hit, e.g. "Have cognitive impairment",
   "History of mental illness", "Evidence of head trauma". `other` is the
   parser's largest false-positive class (277 FP, precision 0.273).
2. **Missed negation (74 rows, all in one direction: gold negated, parser not).**
   The NegEx scope only sees a trigger in the same clause, so it misses negation
   inherited from a preceding list heading ("No concurrent uncontrolled illness,
   including ... Ongoing or active infection") and forms like "negative
   pregnancy test" or "non pregnant". The parser never over-negates.
3. **Condition names are too coarse (573 gold items missed, 48 spurious).**
   Exact-match after casefolding penalises granularity: the parser emits
   "cancer" where the text says "pancreatic cancer", "heart failure" where the
   text says "congestive heart failure". It also never emits pregnancy-related
   conditions ("pregnancy" 30, "breastfeeding" 10) because those are anchors,
   not condition terms.
4. **consent → other (30 rows).** Ability/compliance wording is unmapped:
   "Understand conversational English", "willing to return for follow-up",
   "patient verbally consents".
5. **procedure → other (27 rows).** Devices, imaging and surgical items are
   missed: "No feeding tubes", "MRI must have been obtained ...", "history of
   colorectal surgery".
6. **Drug names missed (122 gold items).** The drug vocabulary is small:
   "lapatinib", "everolimus", "immunosuppressants", "IFN-alpha", "dietary
   supplements" are all absent from the parser output.
7. **prior_treatment → other (23 rows).** Prior radiotherapy/surgery history is
   not matched, e.g. "must have had brain irradiation", "Recovered from prior
   therapy" is matched but "Prior history of cardiomyopathy ... angioplasty" is
   not.
8. **age → other (14 rows).** Age regexes expect years wording: "\<= 3 days old",
   "Patients aged over 20", "Age 17.99 or younger" fall through.
9. **medication → other (14) and lab_value → other (13).** e.g. "At least 7 days
   since prior and no concurrent CYP3A4 inhibitors", "SGOT or SGPT ≤ 2.5 times
   upper limit of normal".
10. **Lab slot is nearly unusable under exact match (33 gold checks missed,
    2 matched).** When both sides extract a lab, name/threshold/comparator are
    close (name 0.75, comparator 1.0, threshold 1.0) but the unit is wrong 62%
    of the time (unit subfield accuracy 0.375) because the parser leaves the
    unit empty when the text has one (e.g. "" vs "cells/mm3").

Also notable: 38 segmentation errors are mostly section headers emitted as
criteria ("DISEASE CHARACTERISTICS:", "PRIOR CONCURRENT THERAPY:",
"Eligible participants will:"), i.e. the segmenter keeps headings as rows.
Confidence calibration is poor: the high-confidence bucket (>=0.8, 135 rows) is
only 27.4% correct at row level, and ECE is 0.228.

## Shared label store caveat

`data/labeling/v1/labels.jsonl.zst` also contains a second LLM pass from a
parallel annotator (`llm-annotator-dsv`, 858 labels). Running the evaluate
command from the protocol against the shared store therefore scores the
consensus of the two annotators, not this pass alone:

- consensus: segmentation 96.2%, kind macro F1 **0.660**, negation 93.0%, ECE 0.100
- disputed and excluded from that report: kind 100, slots 273, negated 17
  (729 of 858 rows scored for kind)

The `report.md` / `report.json` in `data/labeling/v1` were regenerated from
this annotator's labels only (`llm-annotator-v1`), which is what the headline
numbers above describe. The consensus numbers are the better estimate of
"what two independent LLM annotators agree the parser gets wrong", while the
single-annotator numbers are the honest per-pass measurement.

## Limits

- One LLM annotator, no human spot-check. Kind boundaries (condition vs
  comorbidity vs other, prior_treatment vs procedure) and slot granularity are
  judgement calls; a human labeler would likely differ on dozens of rows.
- Polarity is inferred from text alone and is not scored by `evaluate.py`; it
  is recorded in the label store but does not affect the numbers above.
- Slot names are free text, so exact-match P/R is a lower bound on the parser's
  extraction quality rather than a like-for-like comparison with its canonical
  vocabulary.

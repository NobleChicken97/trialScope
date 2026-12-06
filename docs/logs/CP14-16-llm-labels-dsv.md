These labels were produced by an LLM annotator (DeepSeek V4.1 Flash) following the protocol, not by a human. The pre-registered gate requires hand labels; treat these numbers as a proxy until a human spot-check upgrades them.

# CP14-16 - independent LLM annotation pass and parser score (DeepSeek V4.1 Flash)

Stated once more because the tool's Markdown template says "human labels" in its
own header: the label store rows used here carry `labeler = llm-annotator-dsv`.
No hand label exists in this pass.

## What was done

- Read `data/labeling/v1/README.md` and the kind taxonomy in
  `crates/eligibility/src/criterion.rs` / `python/eligibility_parser/classify.py`.
- Annotated all 858 rows from the criterion text only: `label_kind`,
  `label_polarity`, `label_negated` and a **full** `label_slots_json`
  (`conditions`, `drugs`, `lab`, `time_window`) on every row. Nothing was left
  blank, so the score does not fall back to parser values on any row.
- `labeler = llm-annotator-dsv` on every row; no parser field was edited and no
  row was added, removed or reordered. Notes were written only where the text
  was ambiguous or a slot model limitation applied.
- The working view showed the parser columns next to the text (they are part of
  the export), so anchoring cannot be excluded by construction; the pass is
  still independent in outcome: 389 of 824 scorable rows got a different kind
  from the parser, and 61 negations were flipped, so this is not an
  endorse-the-parser pass. Every value written came from reading the text.
- Wrote `data/labeling/v1/export_llm_dsv.csv` (858 rows, UTF-8, LF).

Conventions used for judgment (needed because polarity/negation are not stated
in the text):

- `label_polarity` is semantic: a requirement is inclusion, a disqualifier is
  exclusion. Where a trial lists a disqualifying sentence under its inclusion
  block, the semantic reading wins.
- `label_negated` is criterion-level: true when the main predicate asserts
  absence or prohibition (`No prior chemotherapy`, `Not pregnant`, `negative
  pregnancy test`), not only when a NegEx trigger scopes over a condition/drug
  anchor.
- `split` only when the row contains checks of **different** types or clearly
  separate sentences (a blob with age + labs + pregnancy). A list of same-type
  disqualifiers (several conditions, several lab checks) stays one criterion.
- `merge_next` for section headers and list lead-ins (`PATIENT CHARACTERISTICS:`,
  `Eligible participants will:`), `merge_prev` for sentence continuations.

## Headline numbers

| metric | value |
|---|---|
| rows labeled | 858 / 858 exported (100%) |
| kind accuracy | 56.9% (469 / 824 scorable) |
| **kind macro F1** | **0.637** |
| segmentation accuracy | 96.0% (824 / 858; 34 directive rows) |
| negation accuracy | 92.9% (797 / 858) |
| conditions P / R / F1 | 0.552 / 0.115 / 0.190 |
| drugs P / R / F1 | 0.812 / 0.107 / 0.190 |
| lab P / R / F1 | 0.375 / 0.088 / 0.143 |
| time_window P / R / F1 | 0.984 / 0.663 / 0.792 |
| ECE (all fields correct) | 0.187 |

## Per-kind

| kind | precision | recall | F1 | support |
|---|---:|---:|---:|---:|
| age | 1.000 | 0.700 | 0.824 | 50 |
| sex | 0.000 | 0.000 | 0.000 | 3 |
| condition | 0.905 | 0.386 | 0.541 | 272 |
| stage | 0.750 | 0.600 | 0.667 | 5 |
| prior_treatment | 0.727 | 0.571 | 0.640 | 56 |
| medication | 0.667 | 0.578 | 0.619 | 45 |
| lab_value | 0.893 | 0.532 | 0.667 | 47 |
| performance_status | 1.000 | 0.875 | 0.933 | 8 |
| pregnancy | 0.930 | 0.930 | 0.930 | 43 |
| comorbidity | 0.880 | 0.759 | 0.815 | 29 |
| procedure | 0.556 | 0.377 | 0.449 | 53 |
| lifestyle | 0.905 | 0.679 | 0.776 | 28 |
| consent | 0.976 | 0.519 | 0.678 | 79 |
| other | 0.245 | 0.887 | 0.384 | 106 |

`sex` has zero recall on 3 support rows: `female`, `both sexes`,
`Male and female` all fall through to `other`.

## Ten worst error patterns

Counts are rows; 389 of 824 scorable rows have a kind error and 295 of those
(75.8%) are the parser answering `other`.

1. **`condition` -> `other` (140 rows).** The classifier relies on a handful of
   regexes (`diagnosis of`, `history of`, `disease|disorder|syndrome`) and on a
   small condition lexicon; a bare named disease or symptom is missed:
   `Unstable angina pectoris`, `No intractable nausea or vomiting`,
   `Peripheral neuropathy`, `Corneal scarring`, `bleeding disorder`,
   `joint replacement`-style findings, and dozens of `No <condition>` rows.
2. **`consent` -> `other` (35).** Language, literacy, telephone, transport,
   insurance and follow-up logistics: `Understand conversational English`,
   `Have the ability to use a telephone without assistance`,
   `Plan to move away from the Boston area in less than 30 months`,
   `Resident in the UK`, `covered by health insurance`.
3. **`procedure` -> `other` (27).** Devices, tubes and interventions:
   `No feeding tubes`, `No requirement for IV alimentation`,
   `Patient implanted ... with an ICD`, `Uterine balloon tamponade`,
   `Arterial embolization`, `Elective knee ligament surgery`.
4. **`lab_value` -> `other` (20).** Lab checks without a recognised unit token
   or with a derived/qualitative result: `SGOT or SGPT <= 2.5 times upper limit
   of normal`, `Cardiac ejection fraction normal by echocardiogram or MUGA`,
   `Genotype 1 HCV RNA >= 100,000 IU/mL`, `Positive test results for HBsAg...`.
5. **`prior_treatment` -> `other` (17).** Prior procedures and washout windows
   phrased without the lexicon: `must have had brain irradiation`,
   `No prior lapatinib or everolimus`, `More than 28 days since prior
   investigational agents`, `Previously received organ or stem cell
   transplantation`.
6. **`age` -> `other` (15).** Age written outside the compiled patterns:
   `Adults >/= 18 years`, `age > 18 years`, `<= 3 days old`,
   `grater than 18 year old` (sic), `Adult`.
7. **`medication` -> `other` (15).** Drug classes rather than drug names:
   `no concurrent CYP3A4 inhibitors`, `CYP3A4 inducers`,
   `herbal or dietary supplements`, `drugs to treat or prevent herpesvirus
   infections`.
8. **Segmentation (34 rows, 4.0%).** 15 `split` blobs (numbered lists, whole
   `PATIENT CHARACTERISTICS` paragraphs, two contraindication lists in one row)
   and 19 fragments (14 `merge_next` headers such as `PATIENT CHARACTERISTICS:`
   and `Eligible participants will:`, 5 `merge_prev` continuations such as
   `2 alopecia are an exception`). 11 of the header fragments were also
   classified `other`, so they are counted twice.
9. **Negation under-detection (61 rows, 7.1%).** Every miss is parser
   `negated=false` against gold `true`: `No feeding tubes`,
   `No malabsorption syndrome`, `No prior chemotherapy`,
   `No untreated (non-irradiated) brain metastases`. The NegEx implementation
   needs a condition/drug/lab anchor in the same clause; when the negated
   concept is a procedure, a therapy or an unlisted symptom, the flag stays
   false.
10. **Non-`other` kind confusions (94 rows).** `condition` -> `procedure` 9
    (procedure keywords hijack: `biopsy proven ... malignancy`),
    `condition` -> `medication` 6, `condition` -> `prior_treatment` 4,
    `other` -> `condition` 4, `procedure` -> `condition` 3,
    `procedure` -> `medication` 3, `medication` -> `prior_treatment` 3,
    `prior_treatment` -> `condition` 3.

## Slot extraction: the main failure is sparsity, not wrong values

The parser fills far fewer slots than the text supports: conditions on 88 rows
vs 322 in the gold, drugs on 15 vs 61, lab on 8 vs 34. That is what drives
recall (0.115 / 0.107 / 0.088); precision is respectable for drugs (0.812) and
conditions (0.552).

- Condition FPs are dominated by naming granularity, not invention: 21 of 47
  FPs are the generic token `cancer` where the gold names the specific tumour
  (`pancreatic cancer`, `breast cancer`, `bladder cancer`). The evaluator
  compares normalised strings exactly, so `cancer` vs `pancreatic cancer`
  counts as both an FP and an FN. Read conditions precision as a little
  pessimistic.
- Drugs: 3 FPs, 108 FNs; the parser only knows a short drug list
  (`lapatinib`, `corticosteroids`, `aspirin`, ...) and misses classes
  (`CYP3A4 inhibitors`, `immunosuppressants`, `taxanes`).
- Lab: 3 TP, 5 FP, 31 FN. When both sides extract a check, comparator and
  threshold are perfect (1.000) and name 85.7%, but unit 42.9% because the gold
  keeps the unit as written (`times ULN`, `G/L`, `million/mL`) where the parser
  normalises or drops it.
- Time window is the parser's best slot (P 0.984, R 0.663).
- 27 rows carry a lab check in the gold that the parser does not extract, and
  rows that list several lab checks (e.g. `NCT00003780` criterion 1: WBC,
  platelets, bilirubin and creatinine) force `lab=null` in the gold because the
  slot model holds one check; those rows count as FN and are a schema
  limitation, not a parser bug.

## Calibration is inverted

| bucket | n | accuracy | mean confidence |
|---|---:|---:|---:|
| low (<0.5) | 364 | 23.1% | 0.30 |
| medium (0.5-0.8) | 326 | 47.5% | 0.60 |
| high (>=0.8) | 134 | 34.3% | 1.00 |

The 1.0-confidence rows are no better than the 0.5-0.8 band (34.3% vs 47.5%),
so confidence cannot be used to route review. ECE 0.187.

## Caveats

- These are LLM labels, not hand labels. The pre-registered gate in the PRD
  needs human labels; this pass is a proxy and a bias check, not the gate.
- Names are matched as normalised strings. Gold uses specific disease names
  where the parser uses a generic lexicon term; that inflates condition FNs and
  FPs by roughly 21 rows (a granularity penalty, not invented concepts).
- A list of same-type disqualifiers was kept as one criterion; a different
  annotator may legitimately `split` those rows, which would move segmentation
  accuracy and remove rows from the kind denominator.
- `label_polarity` is not scored by `evaluate.py` (there is no polarity metric),
  so the polarity column affects only kappa, which is n/a with one labeler.

## Reproduction

```sh
PYTHONPATH=python .venv/bin/python -m labeling.import_labels \
    --csv data/labeling/v1/export_llm_dsv.csv --out data/labeling/v1
PYTHONPATH=python .venv/bin/python -m labeling.evaluate \
    --labels data/labeling/v1/labels.jsonl.zst \
    --rules data/eligibility/v1/rules.jsonl.zst --out data/labeling/v1
```

Output copied to `data/labeling/v1/report_dsv.md` and `report_dsv.json`; the
label store is keyed by `(trial, criterion, labeler)` so the other annotator's
labels are untouched. Import summary: 858 imported, 858 criteria, coverage
100%, labelers `{'llm-annotator-dsv': 858}`.

# CP14-16 parser v2: ontology concepts, negation scope and richer rules

> **The labels used here were produced by LLM annotators, not by humans.** They are a proxy for the
> pre-registered gate, which requires hand labels. Read every number below as "agreement with an
> LLM annotator following the protocol", not as human-verified quality.

Parser version 2 of `python/eligibility_parser`, scored against both independent LLM annotation
passes (`export_llm.csv` - llm-annotator-v1; `export_llm_dsv.csv` - llm-annotator-dsv). The
baseline for each pass is its own single-annotator report from CP14-16.

## What changed

### 1. Negation scope across lines (`parser.py`, `slots.py`)

- `parse_trial` now carries a negated list heading into the items that follow it: after a heading
  that asserts absence and ends with `:` ("No history of:", "No concurrent uncontrolled illness,
  including ...:") every following item is negated until a sentence-like item (modal/finite verb),
  a new heading or a period ends the list.
- Anchor coverage was widened: the MeSH/RxNorm mentions, lab analytes and a medical-content
  vocabulary ("feeding tubes", "alimentation", "irradiation", "transfusion", ...) now all open a
  negation scope, so "No feeding tubes" or "No malabsorption syndrome" is flagged without a
  dictionary condition.
- Triggers gained the `non-` prefix forms actually used in the corpus ("non pregnant",
  "non smoking", "non breast feeding") with a lookahead so "non-Hodgkin's lymphoma" is not negated.

### 2. Concept dictionaries (`concepts.py`)

New module that reads `data/ontologies/mesh_terms.tsv.zst` and `rxnorm_terms.tsv.zst` (built by
`python/nlp/ontology.py`) and does longest-match phrase lookup. It degrades to no matches when the
files are absent, and `ELIGIBILITY_ONTOLOGY_DIR` overrides the directory.

- Generic English entry terms ("patients", "history", "who", "treatment") are filtered, as are
  terms that belong to another extractor (surgery, lab analytes, consent logistics, drugs) or that
  name a body part, measurement or procedure.
- A filtered long phrase falls back to its shorter valid sub-phrase, so "HIV infection" yields
  "HIV" and "seizure disorder" yields "seizure".

### 3. Classification (`classify.py`)

- `condition`: ontology matches are now a strong signal (the old regex/lexicon fallback missed
  bare disease names).
- `consent`: language/literacy words, telephone, insurance, residency/transport, questionnaires,
  refusal, guardianship, reading/writing/speaking/understanding.
- `procedure`: devices and implants (ICD, pacemaker, catheter, feeding tube), surgery types,
  anaesthesia, transfusions, IVF/ICSI/embryo transfer, PCI/CABG/CAG, embolization, monitoring.
- `lab_value`: SGOT/SGPT, amylase/lipase, calcitonin, HCV RNA, HBsAg, organ/marrow function,
  ULN phrasing, blood pressure, ejection fraction, viral load, sperm count.
- `medication`: drug classes (CYP inhibitors/inducers, supplements, H2 blockers, PPIs, antacids,
  bisphosphonates, GnRH, protease inhibitors, neuromuscular blockade, ...).
- `prior_treatment`: prior/previous + content, lines of therapy, neoadjuvant/adjuvant,
  irradiation, vaccines, participation in a trial, prior ESA/paclitaxel/platinum.
- `age`: day/month-old infants, backslash comparators (`\<=`, `\>/=`), "aged over", "18 years and
  above", "under/below N years", decimal ages and a bare "Adult".
- `sex`: bare "female"/"male", "both sexes", "male and female".
- `stage`: stage suffixes (IIIB) and cross-reference fragments ("See Disease Characteristics")
  are no longer forced into `condition`.

### 4. Slots (`slots.py`)

- Conditions and drugs merge the built-in lexicon with the dictionaries; the longest specific
  match wins ("pancreatic cancer", "congestive heart failure"), and multiple conditions per
  criterion are kept.
- Lab checks: markdown escapes (`\<=`) are handled, multi-analyte names ("SGOT or SGPT"),
  `× ULN` and more unit spellings, parenthesized abbreviations ("Total bilirubin (TBIL)").
- Time windows: "More than 28 days since", "At least 6 months before", "past year",
  "4 weeks after", "six weeks postoperatively"; a comparator window never fires on an age bound.
- Extra `labs` field: the Rust `Slots` model holds one lab check, so the first stays in `lab` and
  `parse_trial` also writes the full list to `labs`. `crates/server/src/rules.rs` deserializes
  without `deny_unknown_fields`, so the Rust reader ignores it, and the evaluator reads only the
  known slots. The per-criterion helpers keep the canonical five-key shape unless asked
  (`extra_labs=True`), because the property tests pin that shape.

## Scores: before -> after

Both passes are scored against the rule store built from the full parsed store
(133,879 criteria from 9,000 records, 8,984 with eligibility text; unstructured rate 0.118).

### Headline

| metric | v1 before | v1 after | dsv before | dsv after |
|---|---:|---:|---:|---:|
| kind macro F1 | 0.617 | **0.778** | 0.637 | **0.789** |
| kind accuracy | 56.0% | **73.8%** | 56.9% | **74.8%** |
| negation accuracy | 91.4% | **96.4%** | 92.9% | **96.0%** |
| segmentation accuracy | 95.6% | 95.6% | 96.0% | 96.0% |
| calibration ECE | 0.228 | 0.586 | 0.187 | 0.607 |

ECE got worse: confidence is 1.0 whenever a kind and any slot were extracted, and the parser now
extracts slots on many more rows while exact slot matching stays strict, so the high-confidence
bucket is less accurate. No confidence model was changed; do not use confidence for routing yet.

### Slots (precision / recall)

| slot | v1 before | v1 after | dsv before | dsv after |
|---|---:|---:|---:|---:|
| conditions | 0.543 / 0.090 | 0.331 / **0.490** | 0.552 / 0.115 | 0.267 / **0.492** |
| drugs | 0.875 / 0.103 | 0.721 / **0.360** | 0.812 / 0.107 | 0.750 / **0.421** |
| lab | 0.250 / 0.057 | 0.667 / **0.571** | 0.375 / 0.088 | 0.433 / **0.382** |
| time_window | 0.968 / 0.682 | 0.835 / **0.750** | 0.984 / 0.663 | 0.861 / **0.739** |

Recall is up on every slot in both passes; condition precision drops because the parser now names the
specific concept where it used to stay silent (a miss is an FN either way, but exact-name matching
turns a "generic word" into an FP + FN pair). Lab sub-field accuracy when both sides extract a
check: name 0.926, comparator 1.000, threshold 1.000, unit 0.815 (v1).

### Per-kind F1 deltas

| kind | v1 before | v1 after | delta | dsv before | dsv after | delta |
|---|---:|---:|---:|---:|---:|---:|
| age | 0.819 | 0.969 | +0.150 | 0.824 | 0.990 | +0.166 |
| comorbidity | 0.571 | 0.500 | -0.071 | 0.815 | 0.735 | -0.080 |
| condition | 0.535 | 0.748 | +0.213 | 0.541 | 0.761 | +0.220 |
| consent | 0.690 | 0.807 | +0.117 | 0.678 | 0.819 | +0.141 |
| lab_value | 0.727 | 0.821 | +0.094 | 0.667 | 0.782 | +0.115 |
| lifestyle | 0.784 | 0.881 | +0.097 | 0.776 | 0.897 | +0.121 |
| medication | 0.568 | 0.771 | +0.203 | 0.619 | 0.788 | +0.169 |
| other | 0.419 | 0.442 | +0.023 | 0.384 | 0.440 | +0.056 |
| performance_status | 1.000 | 1.000 | 0 | 0.933 | 0.933 | 0 |
| pregnancy | 0.892 | 0.892 | 0 | 0.930 | 0.930 | 0 |
| prior_treatment | 0.552 | 0.716 | +0.164 | 0.640 | 0.698 | +0.058 |
| procedure | 0.410 | 0.690 | +0.280 | 0.449 | 0.623 | +0.174 |
| sex | 0.000 | 0.857 | +0.857 | 0.000 | 0.857 | +0.857 |
| stage | 0.667 | 0.800 | +0.133 | 0.667 | 0.800 | +0.133 |

Comorbidity is the only kind that dropped: several rows it used to own are now condition
(the ontology makes `condition` win where the comorbidity regex was the only signal).

## Decisions and known limits

- **The exclusion section header is not treated as negation.** The brief suggested inheriting from
  "Exclusion Criteria". In the labels, exclusion-section rows are overwhelmingly *not* negated
  (v1: 13 of 475 negated; dsv: 11 of 475), so inheriting would flip roughly a thousand rows to a
  wrong `negated=true`. The section polarity is already inherited through `Segment.polarity`;
  only headings that themselves assert absence open a negation scope.
- **"Negative pregnancy test" stays `negated=false`.** The v1 test suite pins that exact case, and
  the brief requires the 113 existing tests to stay green. Bare "negative X" is therefore not a
  trigger; "negative for X" is. The pregnancy concept is suppressed as a condition when a test word
  follows it.
- **Condition names are the matched surface form, not the MeSH canonical name.** The label scheme
  uses the text's own names. On the dev harness, emitting surface+canonical instead of the surface
  alone dropped condition F1 from 0.404 to 0.310 on the v1 labels (canonical added far more false
  positives than true positives). The canonical name and concept id remain available on `Mention`
  for callers that want them.
- **Multi-lab is schema-limited.** See the `labs` field above: only the first check is visible to the
  Rust model; the rest are informational.
- **Units are normalized, the gold keeps them as written.** Existing tests pin canonical units
  (`K/uL` -> `cells/uL` with a scaled threshold), so e.g. gold `cells/mm3` cannot match even when
  the threshold does. Lab sub-field accuracy is the honest measure of this gap.
- The ontology files are optional at runtime; without `data/ontologies` the parser falls back to
  the built-in lexicon.

## Tests

`python/tests/test_eligibility_parser.py`: 181 tests (113 before, +68 new; target was +40).
The whole `python/tests` suite is 347 tests, all green. `ruff check python` is clean.

## Reproduction

```sh
# rebuild the rule store (writes rules.jsonl.zst + manifest.json)
PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli \
    --input data/parsed/v1 --out /tmp/rules_v2final

# one label store per annotator (the shared store holds both)
PYTHONPATH=python .venv/bin/python - <<'PY'
from labeling.common import iter_jsonl_zst, write_jsonl_zst
rows = list(iter_jsonl_zst("data/labeling/v1/labels.jsonl.zst"))
for labeler, out in (("llm-annotator-v1", "/tmp/labels_v1.jsonl.zst"),
                    ("llm-annotator-dsv", "/tmp/labels_dsv.jsonl.zst")):
    write_jsonl_zst(out, [row for row in rows if row["labeler"] == labeler])
PY

PYTHONPATH=python .venv/bin/python -m labeling.evaluate \
    --labels /tmp/labels_v1.jsonl.zst --rules /tmp/rules_v2final/rules.jsonl.zst --out /tmp/report_v1
PYTHONPATH=python .venv/bin/python -m labeling.evaluate \
    --labels /tmp/labels_dsv.jsonl.zst --rules /tmp/rules_v2final/rules.jsonl.zst --out /tmp/report_dsv
```

## Follow-up: evidence-derived confidence and multi-lab end-to-end

> Same label caveat as the top of this file: the labels come from LLM annotators following the
> protocol, not from humans. Every number below is agreement with that proxy.

### Multi-lab is no longer schema-limited

The earlier note ("Multi-lab is schema-limited") is superseded:

- `Slots` (`crates/eligibility/src/criterion.rs`) now carries `labs: Vec<LabCheck>` next to the
  legacy `lab: Option<LabCheck>`. `lab` mirrors `labs[0]`; `Slots::lab_checks()` returns `labs`
  and falls back to `lab` when `labs` is empty, so callers that only built the old field keep
  working.
- `crates/server/src/rules.rs` deserializes `labs` with `#[serde(default)]`: old rule files
  (`lab` only) load and are normalised to a one-element `labs`, new files load both and `lab` is
  forced to `labs[0]`.
- The matcher evaluates every check with AND semantics: one violated check violates the
  criterion, otherwise one unknown check makes it unknown, and only all-satisfied is satisfied.
  A single check keeps the old per-check reason. This is documented on `evaluate_lab_value` and
  on `Slots::labs`.
- The parser emits `labs` for every non-empty lab list in `parse_trial` (first check still in
  `lab`). `extract_slots` keeps the canonical five-key shape by default; the property tests
  that pin that shape were updated deliberately, not by accident.

Tests: two-lab matcher cases (both satisfied / one violated / one unknown),
`Slots::lab_checks` fallback, rules loading of the old and new JSON shapes, and an
end-to-end check that loads the on-disk JSON and evaluates both labs.

### Confidence calibration

The old confidence was 1.0 whenever a kind and any slot were extracted, while exact slot
matching stayed strict - so after parser v2 the high-confidence bucket was the least accurate
one. The new confidence is derived from evidence:

- Bucket key: `(kind, has_slots, negated, lab_unit_present)` from the parser output.
- A row is correct when segmentation is usable and kind, every slot and negation all match the
  label - the same definition `labeling.evaluate` uses for calibration.
- Accuracy is shrunk toward 0.5 with a Laplace prior, `(correct + 1) / (rows + 2)`.
- Both LLM passes are pooled (820 v1 rows + 824 dsv rows). Buckets with fewer than 20 rows are
  not committed; the lookup drops features from the right until it finds a committed parent
  (`(kind, has_slots, negated, lab_unit)` -> `... negated` -> `... has_slots` -> `kind` -> global).
- The 59 committed buckets live in `python/eligibility_parser/calibration.py` with their
  `(rows, correct, confidence)`.

| metric | v1 before | v1 after | dsv before | dsv after |
|---|---:|---:|---:|---:|
| ECE | 0.586 | **0.017** | 0.607 | **0.030** |
| Brier | 0.632 | **0.173** | 0.630 | **0.170** |

Before is the flat parser confidence on the rule store rebuilt from `data/parsed/v1`; after is
the calibrated confidence on the same store. `labeling.evaluate` reports the ECE
(`0.017` / `0.030`); the Brier score is the mean squared error of confidence against the
exact-match outcome.

Kind-level buckets (all prefixes, and the full-key buckets, are in `calibration.py`):

| kind | n | accuracy | confidence |
|---|---:|---:|---:|
| age | 98 | 0.929 | 0.920 |
| comorbidity | 40 | 0.325 | 0.333 |
| condition | 533 | 0.263 | 0.264 |
| consent | 173 | 0.468 | 0.469 |
| lab_value | 80 | 0.212 | 0.220 |
| lifestyle | 61 | 0.164 | 0.175 |
| medication | 108 | 0.167 | 0.173 |
| other | 150 | 0.533 | 0.533 |
| pregnancy | 86 | 0.279 | 0.284 |
| prior_treatment | 146 | 0.274 | 0.277 |
| procedure | 137 | 0.139 | 0.144 |

Full-key buckets with at least 20 rows:

| kind | has_slots | negated | lab unit | n | accuracy | confidence |
|---|---|---|---|---|---:|---:|---:|
| age | False | False | False | 92 | 0.989 | 0.979 |
| comorbidity | True | False | False | 22 | 0.364 | 0.375 |
| condition | False | False | False | 28 | 0.107 | 0.133 |
| condition | True | False | False | 459 | 0.275 | 0.275 |
| condition | True | True | False | 46 | 0.239 | 0.250 |
| consent | False | False | False | 111 | 0.712 | 0.708 |
| consent | True | False | False | 56 | 0.036 | 0.052 |
| lab_value | True | False | False | 28 | 0.000 | 0.033 |
| lab_value | True | False | True | 46 | 0.283 | 0.292 |
| lifestyle | True | False | False | 45 | 0.000 | 0.021 |
| medication | True | False | False | 74 | 0.095 | 0.105 |
| medication | True | True | False | 24 | 0.167 | 0.192 |
| other | False | False | False | 148 | 0.541 | 0.540 |
| pregnancy | False | False | False | 44 | 0.432 | 0.435 |
| pregnancy | True | False | False | 34 | 0.088 | 0.111 |
| prior_treatment | True | False | False | 110 | 0.218 | 0.223 |
| procedure | True | False | False | 107 | 0.056 | 0.064 |

The remaining full-key buckets have fewer than 20 rows and inherit a parent, e.g.
`('age', True, False, False)` (n=6) inherits the age-level 0.920,
`('lab_value', False, False, False)` (n=6) inherits 0.220, and `performance_status`
(no bucket of its own, n=14) inherits the global 0.336.

### Honest caveat

- **LLM proxy labels.** The table is agreement with two LLM annotators, not human-verified
  quality, and it is fitted and scored on the same rows: the ECE/Brier after numbers are
  in-sample. Treat confidence as a routing signal, not a quality certificate.
- **Low values are the point.** Exact slot matching is strict (unit normalisation, surface
  names), so the measured probability that everything matches is low for most buckets. The
  number now says that honestly instead of claiming 1.0.
- The table is derived from the current parser's feature buckets; changing the features or the
  parser output distribution means re-deriving it.

## Follow-up: a confidence source for every kind

> Same label caveat as above: these are LLM annotator labels, not human-verified quality.

`performance_status`, `sex` and `stage` had no committed bucket of their own and inherited the
global 0.336, and the manifest's confidence histogram rounded to one decimal.

### Signature fallback (`calibration.py`)

- The lookup now tries a pooled cross-kind signature after the kind-specific chain:
  `(kind, has_slots, negated, lab_unit)` -> `(kind, has_slots, negated)` -> `(kind, has_slots)` ->
  `(kind,)` -> `('*', has_slots, negated)` -> global. `negated` implies `has_slots`, so only three
  signatures are reachable; all three are committed, so no kind falls through to the global bucket
  any more.
- The whole table was re-derived from a rule store rebuilt from `data/parsed/v1` with both LLM
  passes pooled (1644 rows, one row per annotator and criterion). All 59 pre-existing entries
  reproduce exactly - same rows, correct count and confidence - and three signature buckets are
  new:

| signature | n | accuracy | confidence |
|---|---:|---:|---:|
| `('*', False, False)` | 513 | 0.651 | 0.650 |
| `('*', True, False)` | 999 | 0.189 | 0.190 |
| `('*', True, True)` | 132 | 0.220 | 0.224 |

### Confidence histogram (`cli.py`)

`_confidence_key` now returns the exact value (`repr`, the shortest round-trip form) instead of
`f"{confidence:.1f}"`. With one decimal, distinct values shared a key and the manifest kept only
the last count per key: 9 keys summing to 64,344 of the 133,879 criteria. Two decimals would still
merge values (0.275488 / 0.277027 / 0.284091 all round to 0.28), so the exact form is used: 37 keys
summing to all 133,879 criteria.

### Scores: before -> after this change

| metric | v1 before | v1 after | dsv before | dsv after |
|---|---:|---:|---:|---:|
| ECE | 0.017 | **0.013** | 0.030 | **0.022** |
| Brier | 0.173 | **0.170** | 0.170 | **0.167** |

Kind macro F1 (0.778 / 0.789), negation (96.4% / 96.0%) and segmentation (95.6% / 96.0%) are
unchanged: only the 32 rows of the three kinds moved.

### Per-kind confidence source

| kind | n | accuracy | confidence | source |
|---|---:|---:|---|---|
| age | 98 | 0.929 | 0.920 | kind bucket |
| comorbidity | 40 | 0.325 | 0.333 | kind bucket |
| condition | 533 | 0.263 | 0.264 | kind bucket |
| consent | 173 | 0.468 | 0.469 | kind bucket |
| lab_value | 80 | 0.212 | 0.220 | kind bucket |
| lifestyle | 61 | 0.164 | 0.175 | kind bucket |
| medication | 108 | 0.167 | 0.173 | kind bucket |
| other | 150 | 0.533 | 0.533 | kind bucket |
| pregnancy | 86 | 0.279 | 0.284 | kind bucket |
| prior_treatment | 146 | 0.274 | 0.277 | kind bucket |
| procedure | 137 | 0.139 | 0.144 | kind bucket |
| performance_status | 14 | 0.857 | 0.650 | signature (False, False) |
| sex | 8 | 0.750 | 0.650 (6 rows), 0.190 (2) | signature |
| stage | 10 | 0.100 | 0.650 (4), 0.190 (4), 0.224 (2) | signature |

### Tests

`python/tests/test_eligibility_parser.py` covers the fallback chain (kind bucket beats the
signature, signature is used when the kind has none, every reachable signature is committed) and
the histogram keys (one key per distinct confidence, each round-tripping to its value).
`PYTHONPATH=python .venv/bin/python -m pytest python/tests -q` is green and `ruff check python` is
clean.


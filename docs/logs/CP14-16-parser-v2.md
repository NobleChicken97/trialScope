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

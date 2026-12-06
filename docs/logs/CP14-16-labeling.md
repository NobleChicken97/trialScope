# CP14-16 labeling log - eligibility labeling tool and labeled evaluation harness

Started: 2026-12-06.

Scope: the human-in-the-loop labeling tool and the labeled evaluation harness
for the eligibility parser (PRD 7.6 Evaluation, PRD 13 Verification). It
unblocks CP16 (type F1, slot precision/recall, negation accuracy) and CP17
(matching evaluation) the moment the labels exist.

## What was built

`python/labeling/` (stdlib plus the already-installed `zstandard`):

- `common.py` - shared schema and IO: kinds/polarities/segmentation directives
  mirroring `crates/eligibility/src/criterion.rs`, the export CSV columns, zstd
  JSONL readers/writers with deterministic compression, and validation of the
  partial slot override.
- `export.py` - `--input data/eligibility/v1 --out data/labeling/v1 --trials 75
  --seed 13 --relabel-fraction 0.1`. Two streaming passes over the rule store:
  sample trials deterministically from the sorted ids (fixed seed), then keep
  only their criteria. Writes one pre-annotated row per criterion (parser
  fields filled, label columns empty), a 10% re-label CSV, the protocol
  `README.md` and `export_manifest.json` (seed, counts, source sha256, the
  exported keys).
- `import_labels.py` - `--csv <completed CSV> --out data/labeling/v1`. Validates
  every row (kind or directive, polarity, slot JSON keys/types, boolean
  negation, unique `(trial, criterion, labeler)`, criterion actually exported
  per the manifest), merges into `labels.jsonl.zst` keyed by that triple (a
  re-import replaces the same labeler's row), computes pairwise Cohen's kappa
  per field on double-labeled rows and coverage, and writes
  `labels_manifest.json`.
- `evaluate.py` - `--labels ... --rules ... --out data/labeling/v1`. Joins the
  labels with the parser output and writes `report.md` + `report.json`:
  segmentation accuracy, per-kind and macro F1, item-level precision/recall
  for conditions/drugs and criterion-level for lab/time window (plus lab
  subfield accuracy), negation accuracy, and confidence calibration buckets
  with ECE.
- `python/tests/test_labeling.py` - 46 tests: export determinism and sampling,
  CSV round-trip (including text with embedded newlines), every rejected
  invalid-row class, kappa edge cases (perfect, chance, negative,
  single-category, empty) and hand-computed kind F1, segmentation, slot,
  negation and calibration numbers.

## Export run on the real store

`PYTHONPATH=python .venv/bin/python -m labeling.export --input data/eligibility/v1 --out data/labeling/v1 --trials 75`

- Trials available: 8,984; sampled: 75 (seed 13).
- Criteria rows: 858 (about 11.4 per trial), of which 86 are in
  `export_relabel.csv` for double labeling.
- Polarity: exclusion 475, inclusion 383.
- Confidence: 0.3 - 379; 0.6 - 339; 1.0 - 140.

Kind distribution (13 of 14 kinds present):

| kind | criteria |
|------|---------:|
| other | 400 |
| condition | 121 |
| pregnancy | 46 |
| prior_treatment | 46 |
| consent | 43 |
| age | 39 |
| medication | 39 |
| procedure | 36 |
| lab_value | 28 |
| comorbidity | 25 |
| lifestyle | 23 |
| performance_status | 7 |
| stage | 5 |

`sex` is absent: it is 21 of 133,879 criteria in the whole store, so a
75-trial sample almost never contains one. Macro F1 is averaged over the
kinds present in the labels; judging `sex` needs a re-export with more trials
(or a filtered export) before labeling starts, because re-exporting after
labeling changes the sample and invalidates the labels.

Storage: `data/labeling/` is 180 KB total (`export.csv` 132,525 B,
`export_relabel.csv` 12,244 B, `export_manifest.json` 20,959 B, `README.md`
3,695 B). The labels file will be a few KB.

## How to label and score

1. Open `data/labeling/v1/export.csv` (UTF-8, comma separated, LF). The full
   protocol is `data/labeling/v1/README.md`; the short version:
   - correct only what is wrong: a blank cell means the parser was right;
   - `label_kind`: a kind, or `split` / `merge_prev` / `merge_next` for a
     segmentation error;
   - `label_polarity`: `inclusion` or `exclusion`;
   - `label_slots_json`: partial override, e.g. `{"conditions": ["psoriasis"]}`
     or `{"lab": null}`;
   - `label_negated`: `true` / `false`;
   - `labeler`: required on every reviewed row (otherwise the row is counted
     as not labeled).
2. Give `data/labeling/v1/export_relabel.csv` (86 rows) to a second person
   with a different `labeler` name.
3. Import and score:

```sh
PYTHONPATH=python .venv/bin/python -m labeling.import_labels \
    --csv data/labeling/v1/export.csv --out data/labeling/v1
PYTHONPATH=python .venv/bin/python -m labeling.import_labels \
    --csv data/labeling/v1/export_relabel.csv --out data/labeling/v1
PYTHONPATH=python .venv/bin/python -m labeling.evaluate \
    --labels data/labeling/v1/labels.jsonl.zst \
    --rules data/eligibility/v1/rules.jsonl.zst --out data/labeling/v1
```

The import prints coverage and Cohen's kappa per field; the evaluation writes
`data/labeling/v1/report.md` and `report.json`.

## Checks

- `PYTHONPATH=python .venv/bin/python -m pytest python/tests/test_labeling.py`
  - 46 passed, 0 failed.
- `.venv/bin/ruff check python/labeling python/tests/test_labeling.py`
  - All checks passed.
- Export determinism: a second export of the real store to a scratch directory
  is byte-identical (`cmp`) for both CSVs.
- End-to-end smoke on the real store: two labeled rows were imported into a
  scratch copy and scored against the real rules file; coverage, macro F1,
  negation and ECE all rendered.

## Design decisions

- Blank label = accepted parser output. This is what makes pre-annotation
  cheap, but it means accuracy is measured as "parser minus corrected
  errors"; the report states this and counts every correction.
- Segmentation errors are recorded in `label_kind` as directives so the CSV
  keeps the requested column set; such rows are skipped by type/slot/negation
  metrics.
- `label_slots_json` is a partial override, not a full replacement: the human
  writes only the keys that change.
- Kappa is computed on the raw annotations (blank is a category), i.e. it
  measures agreement on *corrections*. The evaluation resolves blanks against
  the parser first and excludes fields where two labelers still disagree
  (reported as "disputed").
- The import validates `(trial, criterion)` against `export_manifest.json`, not
  against the CSV being edited (which would be circular).

## Limitations and follow-ups

- 858 criteria is 0.64% of the store: per-kind numbers for stage and
  performance_status will have wide error bars, and sex is unmeasured.
- `label_polarity` is collected but not scored yet (the requested metrics do
  not include polarity); it is ready for the CP17 matching evaluation.
- Matching quality (patient-to-trial judgments, false-exclusion tradeoff) is
  CP17 and out of scope here.
- 529 criteria in the whole store contain newlines in their text; the CSV
  quotes them correctly, but spreadsheet tools vary in how they display them.

## Files

- `python/labeling/{__init__,common,export,import_labels,evaluate}.py`
- `python/tests/test_labeling.py`
- `data/labeling/v1/{export.csv,export_relabel.csv,export_manifest.json,README.md}`
- `docs/logs/CP14-16-labeling.md`

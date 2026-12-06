# CP: Python and web test hardening

- Date: 2026-12-06
- Repo: /root/projects/trialscope (WSL2 Ubuntu)
- Scope: `python/tests/**` and `web/**`. No application code was changed.
- Another worker owns `crates/`; it was not touched.

## Counts

| Suite | Before | After | Delta |
| --- | --- | --- | --- |
| Python (pytest) | 213 collected (212 passed, 1 skipped) | 276 collected (275 passed, 1 skipped) | +63 |
| Web (vitest) | 45 tests / 9 files | 63 tests / 13 files | +18 |

The one Python skip is pre-existing: `python/tests/test_ranker.py::test_rust_serving_matches_python`.

## New Python tests

`python/tests/test_ingest_properties.py` (7)
- `test_random_partial_dates_match_the_documented_oracle[0|1|2]`
- `test_partial_date_results_are_canonical_and_idempotent`
- `test_unicode_survives_parse_and_store_round_trip`
- `test_arbitrarily_nested_and_mistyped_studies_never_crash`
- `test_ten_thousand_record_fuzz_never_crashes_and_accounts_for_every_line`

The 10k fuzz asserts a per-line oracle: every line is exactly one of blank,
malformed UTF-8, malformed JSON, non-object, missing NCT id, duplicate NCT id or
parsed, and `input_lines == sum(categories)`.

`python/tests/test_eligibility_properties.py` (6)
- `test_random_fragment_texts_never_crash_and_spans_stay_inside`
- `test_random_slots_have_the_rust_shape`
- `test_empty_inputs_are_handled_without_error`
- `test_negation_scope_marks_the_condition_negated`
- `test_exclusion_header_sets_the_section_polarity`
- `test_lab_threshold_is_parsed_with_its_comparator`

`python/tests/test_labeling_edge_cases.py` (14)
- `test_csv_round_trip_preserves_quotes_newlines_and_commas`
- `test_csv_reader_tolerates_a_utf8_bom`
- `test_kappa_empty_is_none`
- `test_kappa_all_same_labels_is_one_by_convention`
- `test_kappa_length_mismatch_raises`
- `test_kappa_chance_agreement_is_zero`
- `test_kappa_one_annotator_only_has_no_pairs`
- `test_agreement_pairs_two_labelers_and_treats_blank_as_empty`
- `test_agreement_with_three_labelers_counts_every_pair`
- `test_kappa_is_symmetric_and_bounded[0..4]`

`python/tests/test_eval_reference.py` (31)
- `test_metrics_match_the_brute_force_reference[0..19]`
- `test_evaluate_matches_the_brute_force_reference[0..9]`
- `test_zero_and_negative_cutoffs_score_zero`

The reference nDCG/MRR/recall implementations are written from the metric
definitions in the test, not imported from `eval.metrics`.

`python/tests/test_store_corruption.py` (5)
- `test_healthy_store_decompresses`
- `test_truncated_docs_file_raises_a_clean_zstd_error`
- `test_truncated_nct_index_raises_a_clean_zstd_error`
- `test_manifest_sha256_detects_a_corrupted_docs_file`
- `test_iter_jsonl_zst_raises_on_a_corrupted_file`

## New web tests

`web/src/components/MatchPage.test.tsx` (+3)
- `passes axe on the API error state`
- `passes axe on the empty-results state`
- `passes axe with a result card expanded`

`web/src/components/MatchResultCard.test.tsx` (new, 3)
- `wires aria-expanded and aria-controls to the criteria panel`
- `passes axe collapsed and expanded`
- `passes axe when no criterion could be decided`

`web/src/components/Filters.test.tsx` (new, 3)
- `tabulates through the enabled selects in order and skips disabled ones`
- `activates Clear filters from the keyboard and resets every select`
- `reflects a selection in the composed query and the active filter list`

`web/src/lib/snippet.test.tsx` (new, 6)
- `renders <mark> highlights as elements around the marked text`
- `neutralizes a </mark><script> injection: only text is produced`
- `keeps other tags as literal text even inside a mark`
- `treats an injected opening tag as a highlight, never as markup`
- `survives unbalanced marks without dropping text`
- `uses the key prefix so multiple snippets can share a tree`

`web/src/lib/router.test.tsx` (new, 1)
- `useRoute history integration > follows back and forward navigation through the hash`

`web/src/components/SearchPage.test.tsx` (+1)
- `passes axe on the empty-results state`

`web/src/App.test.tsx` (+1)
- `restores the previous and next page on back and forward`

## Verification

| Command | Result |
| --- | --- |
| `PYTHONPATH=python .venv/bin/python -m pytest python/tests -q` | PASS, exit 0. junit: `tests="276" errors="0" failures="0" skipped="1"` |
| `.venv/bin/ruff check python` | PASS, `All checks passed!` |
| `cd web && npm test` | PASS, 13 files, 63 tests |
| `cd web && npm run lint` | PASS, exit 0 |
| `cd web && npm run build` | PASS, `tsc -b && vite build`, exit 0 |

## Coverage

- `.venv` has no `coverage` package and no `hypothesis` (checked with `pip list`);
  `web/package.json` has no `@vitest/coverage-v8`. Nothing was installed.
- Scoped stdlib trace run:
  `.venv/bin/python -m trace --count --summary --missing --ignore-dir=.venv
  --ignore-dir=/usr/lib/python3.12 -C /tmp/tracecov --module pytest
  python/tests/test_eval_reference.py -q`
  reports `87 93% eval.metrics` - the new reference tests alone cover 93% of
  the lines in `python/eval/metrics.py`.
- Full-suite Python coverage and web coverage were **not measured**; test counts
  are the metric for those.

## Bugs and observations

No application bug caused a failing new test. Two observations were recorded
but not fixed (both are outside a clearly minimal fix):

1. **Truncated zstd is not always a ZstdError.** Truncating a compressed JSONL
   file surfaced as `json.JSONDecodeError` after consuming no records, not as
   `zstd.ZstdError`: the frames carry no checksum, so the JSON layer is what
   catches a mid-line cut. `test_iter_jsonl_zst_raises_on_a_corrupted_file`
   accepts any clean failure and asserts no record is fabricated. For stores,
   the manifest sha256 is the reliable corruption detector and is covered by
   `test_manifest_sha256_detects_a_corrupted_docs_file`.
2. **`parse_study(..., max_field_chars=0)` can emit `""`** for text fields,
   where `ingest/schema.py` documents "None when the registry has no value,
   never empty". It is reachable through `ingest.cli --max-field-chars 0`.
   Downstream code treats `""` as missing, so the impact is low; no fix was
   made for a pathological configuration.

## Notes

- jsdom does not implement the native `<select>` popup (a keyboard probe with
  ArrowDown/Enter left the value unchanged), so the filter keyboard tests verify
  tab order, that disabled match-only selects are skipped, keyboard activation
  of "Clear filters", and use `selectOptions` for the change event a keyboard
  selection produces. This limitation is documented in the test file.
- All new and edited files use LF line endings.

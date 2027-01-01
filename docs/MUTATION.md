# Mutation testing policy

Mutation testing rewrites small pieces of the code (flip a comparison,
replace `+` with `-`, return a different value) and checks that the test
suite notices. A mutation the suite does **not** notice - a survivor - is a
test gap with a concrete address: this exact line, changed this exact way,
changes nothing observable. This document is the policy for the `mutation`
job in CI ([CI.md](CI.md)); the job itself is described there under
"Mutation testing (nightly / manual)".

## Scope

- **In scope, v1:** `crates/eligibility/src/matcher.rs` only, selected by
  `examine_globs` in [.cargo/mutants.toml](../.cargo/mutants.toml). The
  matcher decides satisfied/violated/unknown for trial criteria, so a
  survivor there is a patient-eligibility error the suite failed to catch -
  the highest-blast-radius `browspriv-eligibility` surface.
- **Out of scope, for now:** the rest of the eligibility crate (`lib`,
  `profile`, `criterion`, `explanation`, `relevance`) and every other crate.
  Widening is deliberate and one file at a time: add the glob, record the
  expected survivor count and shard runtime here, and land it only once the
  previous file's survivors are triaged. A whole-crate run on day one would
  bury the signal under hundreds of untriaged survivors.
- The config file sets no `exclude_globs` in v1. Exclusions are earned from
  real `mutants.out/` reports (below), never predicted.

## Outcome vocabulary

From the cargo-mutants book (https://mutants.rs/):

- **caught** - a test failed with the mutation applied. This is the goal.
- **missed** - all tests still passed. This is a test gap: act on it.
- **timeout** - the mutated run was killed at the timeout (20s here). The
  mutation may loop forever, or the timeout is too low. Investigate; do not
  just raise the number.
- **unviable** - the mutation does not compile. Inconclusive, no action
  needed, and no penalty: unviable mutants do not fail the job.

## Triage workflow

The job is strict: any missed or timed-out mutant exits non-zero, fails its
shard, and fails the nightly `ci-status`. A red nightly is therefore the
expected mechanism for surfacing gaps, and every survivor gets exactly one
of these dispositions before the run is called green again:

1. **Kill it with a test.** Write the test that distinguishes the mutated
   behaviour from the real behaviour, land it with the change, and re-run
   the affected shard locally until that mutant is caught. This is the
   default disposition; "survivor" should usually mean "missing test named
   precisely".
2. **Documented equivalent.** If the mutation is genuinely equivalent (no
   observable behaviour can differ - e.g. a formatting-only or debug-output
   expression), exclude it in [.cargo/mutants.toml](../.cargo/mutants.toml)
   with an `exclude_re`/`exclude_globs` entry whose comment states why the
   mutant is equivalent or untestable. An exclusion without that comment is
   not a disposition, it is hiding the gap.
3. **Timeout:** reproduce the single mutant locally, decide whether it
   loops (code issue - fix or exclude per 2) or the 20s bound is simply
   tight for a legitimately slow mutated run (then raise `--timeout` in
   `ci.yml` and the floor in the config together, with the timing recorded
   here).

Review expectations: a PR that touches the matcher and adds an exclusion
must say which mutant it excludes and why; a PR that adds a killing test
should name the mutant (file, line, description from `missed.txt`) it
kills. Local reproduction commands are in [CI.md](CI.md) under
"Mutation testing (nightly / manual)".

## First run record

CI run `53131349565` (recorded 2027-01-01), shards 0-3, scope
`crates/eligibility/src/matcher.rs` only:

- Mutants examined / caught / missed / timeout / unviable (from the four
  shards' `outcomes.json` files): **371 / 256 / 93 / 0 / 22** (~70 s per
  shard, so the 4-shard split is comfortably inside the job timeout).
- Survivors by area: pregnancy helpers (lines 1299-1537) 46, age parsing
  and evaluation (911-1189) 23, wording/`approx_eq`/lab/tokens
  (188-867) 20, ECOG parsing (1620-1630) 4.
- Survivors by function: `pregnancy_test_near` 11,
  `has_negative_pregnancy_test` 11, `has_positive_pregnancy_status` 9,
  `approx_eq` 7, `has_unverifiable_pregnancy_action` 6,
  `age_context_allows` 5, `age_range_partner` 5, `evaluate_lab_check` 5,
  `parse_age_bounds` 4, `parse_ecog_max` 4, `age_number_is_anchored` 3,
  `positive_test_status` 3, `may_be_eligible_wording` 2,
  `AgeBounds::describe` 2, `shares_token` 2, `single_age_says_max` 2,
  `has_pregnancy_guidance` 2, `has_pregnancy_plan` 2, `evaluate_age` 2,
  and one each in `apply_negation`, `word_tokens`, `is_year_unit`,
  `is_age_word`, `is_pregnancy_word`, `has_negative_pregnancy_status`.

### Triage outcome

No production logic was changed. Every crafted expectation below matched
the behaviour documented in the code and [safety.md](safety.md), so no
survivor was found to be a suspected production bug; all 93 are
disposed of as follows (counts are **expected** kills/exclusions until
the next dispatch re-measures them):

- **85 killed by tests** (age 20, pregnancy 42, ECOG 3, other 20).
  New tests in the `matcher.rs` test module assert exact outcomes,
  reasons and wording where the result alone cannot separate real from
  mutated behaviour - for example the exact
  `may_be_eligible_wording`/`AgeBounds::describe` strings, lab
  comparators at the exact threshold, age bounds at exactly 18/75/120,
  partial-vs-no-match reason text for `shares_token`, the negated
  reason prefix, and pregnancy phrasings that separate the
  unverifiable, ambiguous and not-pregnant reasons. A few window
  arithmetic mutants are in addition killed because the mutated code
  panics (out-of-bounds slice/index) on inputs the guarded real code
  handles; cargo-mutants counts that panic as caught.
- **8 excluded as equivalent** in [.cargo/mutants.toml](../.cargo/mutants.toml),
  each with a full file:line:col pattern and a comment proving
  equivalence: three window slice-start `+` -> `*` mutants whose extra
  element is a token that can never match the scan predicate
  (`age_number_is_anchored` 1067, `single_age_says_max` 1102,
  `parse_ecog_max` 1622), the same shape in the pregnancy digit scan
  (1537) and negative-test slice (1389), the equal-case
  `low > high` -> `>=` swap in `parse_age_bounds` (1161, swapping equal
  bounds is the identity), and the counsel/precaution `||` -> `&&`
  mutants in `has_unverifiable_pregnancy_action` (1496, 1497), whose
  tokens independently satisfy the `has_pregnancy_guidance` branch of
  the same function.
- **Remaining survivors: re-measured on the next run.** The expected
  outcome is 0 missed for the original 93 (85 caught by the new tests,
  8 excluded above); treat that as the target for the next dispatch to
  confirm, not as a measured result. Any mutant still missed on that
  run, and any newly examined mutant in widened scope, gets the same
  one-of-three dispositions above.

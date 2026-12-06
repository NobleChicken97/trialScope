# ADR 012: Conservative matching and the unknown state

- Status: Accepted (CP17)
- Related: PRD v1.1 sections 7.6 and 14, `docs/logs/CP17.md`,
  `docs/checkpoints.md` (matching gate), `crates/eligibility/src/matcher.rs`,
  `crates/eligibility/src/explanation.rs`, ADR 011

## Context

Matching a patient profile against parsed criteria is the differentiating feature and
the riskiest one: a false exclusion (telling someone a trial is unlikely when it could
fit) is worse than a false inclusion (PRD 14). The parser only extracts what it
recognizes (ADR 011), so most criteria cannot be positively checked; the matcher must
be explicit about missing information instead of guessing.

## Decision

- **Three-valued evaluation, no fourth state**: every criterion evaluates to exactly
  one of `Satisfied`, `Violated` or `Unknown`. `Unknown` covers both "the profile has no
  information" and "this criterion kind is not checked automatically".
- **Unknown is the default under uncertainty.** Free-text profile entries that do not
  match a criterion are *not* evidence of absence: a synonym or an omitted condition
  would turn a match into a false exclusion, so they stay unknown instead of violated.
- **Per-criterion effect table**: inclusion violated -> counts against the trial;
  exclusion satisfied -> counts against; any unknown -> increments `unknown_count`;
  otherwise no effect.
- **Verdict**: at least one criterion against -> `LikelyIneligible`; none against and
  `unknown_count <= max_unknown_for_likely` (default 2) -> `LikelyEligible`; none
  against and more unknowns -> `PossiblyEligible`.
- **Conservative guard**: a *negated exclusion* whose written statement is satisfied is
  downgraded to unknown rather than disqualifying, because the written statement and
  the disqualifying predicate point in opposite directions.
- **Wording**: the only affirmative sentence is
  `MAY_BE_ELIGIBLE_WORDING = "may be eligible based on the information provided"`.
  The crate never states eligibility as a fact.
- **Checked kinds**: age, sex, condition, medication, lab value, performance status
  (ECOG upper bounds only) and pregnancy. Every other kind returns unknown with a
  reason saying it is not checked automatically.
- **Slot matching is phrase containment**: all word tokens of a criterion phrase must
  appear in the profile entry (`diabetes` matches `type 2 diabetes`; `breast cancer`
  does not match a bare `cancer`).
- **The acceptance gate is false exclusion, not accuracy**: <= 10% false exclusion on
  judged-eligible trials at the default setting, with the full tradeoff curve always
  reported.

## Alternatives

- **Two-valued matching** (rejected): missing information becomes a violation, the false-exclusion rate explodes, and the product would exclude trials it cannot judge.
- **Treat unknown as satisfied** (rejected): overstates eligibility and would make `LikelyEligible` meaningless.
- **Only return verdicts when every criterion is known** (rejected): almost nothing would be returned, since ~40% of criteria are unstructured.
- **Learned matcher** (not in v1): no labeled patient-trial data yet; the rule model is the honest baseline.

## Consequences

- Many trials land in `PossiblyEligible`; the grouping is designed to show that rather
  than hide it.
- Calibration ("likely eligible" trials indeed eligible) is not measured: it needs
  labeled patient-to-trial judgments, which do not exist in the repo yet. The 10%
  false-exclusion gate is therefore declared, not demonstrated.
- Matching quality is bounded by slot recall and by the profile extractor (free text
  to structured fields is a separate work item).
- The verdict logic is unit-tested (metamorphic and wording tests in
  `crates/eligibility/tests`), and the negation guard is the only place where a
  satisfied written statement does not disqualify.

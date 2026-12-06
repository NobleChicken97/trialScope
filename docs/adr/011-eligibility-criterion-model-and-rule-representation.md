# ADR 011: Eligibility criterion model and rule representation

- Status: Accepted (CP14-16)
- Related: PRD v1.1 sections 7.6 and 11, `docs/logs/CP14-16.md`,
  `docs/logs/CP14-16-labeling.md`, `crates/eligibility/src/criterion.rs`,
  `python/eligibility_parser/`

## Context

The eligibility engine's first half is parsing free-text criteria into a structured
rule set. PRD 7.6 requires segmentation, classification into 14 criterion types,
slot extraction where feasible (conditions, drugs, lab name/comparator/threshold/unit,
time windows, negation), a parse confidence, the original text span, a compact
structured column in the document store, and a rule that unparseable criteria are kept
as "unstructured" with their text - never dropped. The matcher (ADR 012) consumes this
model, so it has to be explicit about what a slot *means* when it is empty.

## Decision

- **One rule set per trial**: `RuleSet { trial_nct, criteria }`, criteria in source order.
- **One criterion** (`crates/eligibility/src/criterion.rs`):
  `Criterion { id, polarity, kind, slots, confidence, span, text }` where
  - `polarity` is `Inclusion` or `Exclusion`;
  - `kind` is one of 14 variants: `Age, Sex, Condition, Stage, PriorTreatment,
    Medication, LabValue, PerformanceStatus, Pregnancy, Comorbidity, Procedure,
    Lifestyle, Consent, Other`;
  - `slots` is `{ conditions: Vec<String>, drugs: Vec<String>, lab: Option<LabCheck>,
    time_window: Option<String>, negated: bool }` with
    `LabCheck { name, comparator: Lt|Le|Gt|Ge|Eq, threshold: f64, unit }`;
  - `confidence` is `0.0..=1.0`; `span` is `(start, end)`; `text` is the original
    criterion.
- **The parser is the Python rule-based extractor** (`python/eligibility_parser`:
  section detection and bullet/sentence segmentation, ordered regex classification,
  slot extraction with NegEx-style negation and a small lexicon). It emits exactly the
  Rust shape as `rules.jsonl.zst` plus a canonical manifest per version.
- **Confidence is a coarse, explainable scale**: 1.0 = kind plus slots, 0.6 = partial
  (kind but no slots, or other with slots), 0.3 = unstructured (other and no slots).
- **Empty slots mean "not extracted", not "not relevant"**, and `Other` keeps the text.

## Measured

CLI run over the 9,000-study sample: 8,984 trials have eligibility text and a rule set;
133,879 criteria (~14.9/trial); `rules.jsonl.zst` 4,581,066 B from 36,347,590 B
uncompressed. Polarity 54.9% exclusion / 45.1% inclusion. Kind distribution: other
42.7%, condition 13.8%, prior_treatment 6.4%, consent 5.8%, pregnancy 5.6%, medication
5.4%, procedure 5.2%, age 4.6%, lab_value 4.1%, comorbidity 3.1%, lifestyle 1.9%,
performance_status 0.8%, stage 0.6%, sex 0.02%. Confidence 1.0/0.6/0.3 =
19.0/41.2/39.8%. Unstructured rate 39.8%. The parser test suite has 113 tests; the
labeling export sampled 75 trials (858 criteria) for CP16 evaluation.

## Alternatives

- **Trained classifier / sequence tagger** (deferred): PRD allows a small CPU classifier
  only if the rule baseline leaves a clear gap; the F1 evaluation on labels is the gate,
  and the labels are exported but not yet completed.
- **MeSH/RxNorm concept IDs in parser slots** (not in v1): the parser uses a tiny
  built-in lexicon; the concept matcher is the main lever for the unstructured rate.
- **Dropping unparseable criteria** (rejected): the product must be able to say "this
  criterion could not be checked automatically", and dropping would hide unknowns.
- **Full span-accurate multi-lab criteria** (not in v1): one `LabCheck` per criterion;
  range comparators are not parsed.

## Consequences

- ~40% of criteria are unstructured, so the matcher sees many unknowns and must stay
  conservative (ADR 012) - an honest v1 baseline, not a quality claim.
- Empty slots force the matcher to distinguish "no slot" from "slot says no"; the
  three-valued logic handles that, but slot recall bounds matching quality.
- Python spans are character offsets while the Rust field documents byte offsets; they
  agree for ASCII and need fixing before non-ASCII text crosses the boundary.
- The rule JSON is a versioned artifact with a manifest; schema changes need a version.

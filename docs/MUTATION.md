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

## First run: what is not known yet

This wiring was landed without a local cargo-mutants run (the tool is not
installed in the development environment), so survivor count and per-shard
runtime are **unknown until the first nightly or manual dispatch**. Record
both here after that run, and adjust shard count (`matrix.shard` in
`ci.yml`, keeping the `k/n` denominator identical across shards) or the
30-minute job timeout if a shard overruns:

- First run date:
- Mutants examined / caught / missed / timeout / unviable (from the four
  shards' `outcomes.json` files):
- Slowest shard wall time:
- Dispositions taken (tests added, exclusions with rationale):

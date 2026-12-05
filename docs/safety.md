# Safety, Privacy, Legal and Ethics

Status: Draft (CP1). This document expands PRD v1.1 section 14 and is the policy the product, the API and the test suite are checked against. Where it says "must", a CI test or a review checklist item enforces it.

browsPriv is a working project name (formerly TrialScope); nothing in this document depends on the final name.

## 1. Medical disclaimer

- browsPriv is **not a medical device**. It does not diagnose, does not advise on treatment, and does not rank or recommend treatments.
- It is an **informational and educational project**; its output is **not medical advice**.
- The official ClinicalTrials.gov registry entry and the trial contact are the authority for any trial. A clinician decides what, if anything, applies to a person.
- The disclaimer is visible, specific and in plain language on every page of the demo and in every API response (a `safety_statement` field).
- No regulatory compliance is claimed (HIPAA, GxP and similar). Good practices are followed, but compliance is not asserted.

## 2. Wording rules

- Never "you are eligible". Always "may be eligible based on the information you provided", or equivalent wording that keeps the uncertainty.
- The result vocabulary is: **likely eligible**, **possibly eligible**, **likely ineligible** - always with the exact criteria responsible, and unknown criteria listed in their own group.
- The explanation shows each criterion, how it was evaluated, and which profile field was used.
- Never rank or recommend treatments, and never imply that one trial is better or worse for a person.
- Wording is tested, not assumed: the CI safety test fails on any definitive "you are eligible" phrasing (gate: zero occurrences).

## 3. Privacy

- Patient profiles exist **only in memory**, for the duration of a request. Profile text is never written to logs, analytics, caches, error reports or disk.
- Users are warned, before they type, not to enter names, dates of birth or other identifying information (content warning banner on match mode).
- No cookies beyond functional ones. No IP storage; if rate limiting needs a client identifier, it uses a salted, rotating hash.
- Structured logs carry request IDs and explicitly redact user text.
- A short privacy page states all of this in plain language, and ADR 018 records the design.
- CI privacy test: zero profile text in logs, caches or disk.

## 4. The error asymmetry: false exclusion

- Telling someone a trial is unlikely when it could fit (**false exclusion**) is worse than a false inclusion.
- The matcher is tuned toward showing "possibly eligible" with explicit unknowns over silent exclusion: unknown criteria reduce confidence and are listed, they do not exclude.
- The exclusion error rate is reported openly. On judged-eligible trials, the false-exclusion rate at the default setting must be at most 10%, and the full tradeoff curve is always published - never a single number.

## 5. Bias, coverage and limits

- The registry under-represents some populations and conditions, and is skewed toward the US and Europe. Results inherit that skew.
- The limitations page states this. browsPriv does not claim fairness properties it has not measured.
- Coverage is English-language ClinicalTrials.gov only. Other registries and languages are out of scope, and the registry mix is not corrected by any claim of completeness.
- Parsing is conservative: criteria that cannot be parsed are kept as unstructured and reported as "could not be checked automatically", never dropped.
- Every result links to the registry entry and its last update date, so the source can be checked.

## 6. Independence and employer separation

- browsPriv is an **independent personal project** built on public data. It is **not affiliated with any company or sponsor**, and the About page says so.
- No employer data, code, terminology lists, tool names or screenshots are used. Ranking gives no sponsor-specific treatment.
- Before publishing anything related to an employer's industry, the owner reviews the internship agreement on outside projects and IP, and asks HR or a manager if unsure. This is a personal obligation recorded here so the repository stays clean.

## 7. Attribution

- Every dataset, ontology and model is credited with its license in an ATTRIBUTION file: ClinicalTrials.gov, the TREC and BEIR collections, MeSH, RxNorm, ICD and any pretrained model.
- Licensed content that cannot be redistributed is not committed. UMLS and SNOMED CT are avoided by default.
- PubMed text, if ever enabled, is limited to identifiers, titles and short snippets with a link out.
- Data licenses are kept separate from the MIT code license in LICENSE.

## 8. Correction and takedown

- Contact: TBD - an address will be published before any public deployment.
- Process: a request naming the page or record is acknowledged; the registry snapshot is refreshed so withdrawn or corrected records disappear; the fix or removal is recorded in the checkpoint log.
- Registry data is refreshed periodically so withdrawn or corrected trials do not linger in the index.

## 9. Security practices

- Input size caps, timeouts and rate limits on every public endpoint.
- No user-supplied regex is executed without safeguards.
- Admin endpoints are authenticated and never public.
- Secrets live in SSM Parameter Store or Secrets Manager, never in the repository.
- Dependencies are pinned and audited: cargo audit, pip-audit, npm audit, container scanning, pre-commit secret scanning.

## 10. How these commitments are tested

- Safety wording test: zero definitive eligibility phrasing in match output.
- Privacy test: no profile text in logs, caches or disk.
- Presence test: the safety statement appears in every API response and on every page.
- Eligibility wording review: explanations list every criterion's evaluation and every unknown.
- Exclusion report: the false-exclusion rate and the tradeoff curve are part of the benchmark report, not an appendix.

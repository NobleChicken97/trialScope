# Interactive reference layer

Status: **proposal accepted 2026-12-12; first slice in progress.** The owner
asked for clickable criterion terms, a web of related information, and
purposeful hover/focus interaction without overwhelming the main reading task.

## Why

The trial sheet now shows the criterion text, but a reader still has to know
what "chronic kidney injury" or "medications which interfere with glucose
control" mean. The fix is not another paragraph of generated prose. It is a
small, cited reference layer attached to the words that need it.

## Sources

Only public, authoritative consumer-health sources are used. Definitions are
short neutral paraphrases; the source link is the authority.

| Source | Use | Licence / access |
|---|---|---|
| [NCI Dictionary of Cancer Terms](https://www.cancer.gov/publications/dictionaries/cancer-terms) | cancer, chemotherapy, immunotherapy, radiation therapy, chronic kidney disease | US government work; public access |
| [MedlinePlus](https://medlineplus.gov/) (NLM) | diabetes, kidney failure, pregnancy, breastfeeding, HIV, hepatitis, TB, epilepsy, transplant, dialysis, creatinine, HbA1c, blood pressure, blood thinners, steroids | US government work, with some third-party content; link out, do not mirror |
| [CDC](https://www.cdc.gov/) | BMI (if added) | US government work |
| [ClinicalTrials.gov glossary](https://clinicaltrials.gov/study-basics/glossary) | trial terms (phase, arm, placebo) — later slice | US government work |

The first vocabulary lives in `web/src/data/reference.ts`: 21 terms, aliases,
related ids, and a verified source URL each. URLs were checked for HTTP 200 on
2026-12-12.

## Interaction model

1. **Inline term link.** In the parsed criteria list, recognized phrases become
   buttons with a dotted underline. Plain text stays plain. The raw registry
   text is not rewritten; its parsed rows are the place to explore.
2. **Reference panel.** Selecting a term opens a non-modal side panel inside
   the trial sheet: term, definition, source link, related terms, a link to
   search the index for that term, and a visible "general reference, not
   medical advice" note. On phones it becomes a bottom sheet. Focus moves to
   the panel heading; Escape and the close button return focus to the term.
3. **Related web.** Related terms are buttons that swap the panel content.
   This is the "web of information" without a canvas graph that would compete
   with the trial text.
4. **Criteria schematic.** Each stage of FIG. 03 becomes a hover/focus target:
   a small scale-up, stronger stroke, and brighter label. The drawing is an
   enhancement, not the only way to read the information.
5. **Outbound registry note.** The trial sheet explains that a ClinicalTrials.gov
   403 is a rate-limit/edge response, not a missing trial, and that the NCT id
   remains the reliable lookup.

## Safety rules

- No generated definitions. The panel reads from the curated file and links to
  the source.
- No diagnosis, treatment recommendation, or claim that a criterion applies to
  the reader.
- The panel says clearly: "General reference, not medical advice. The study
  team decides how a criterion applies."
- A term match is a reading aid, not a clinical concept extraction. Unknown
  phrases stay plain.
- Every source URL is checked before release; a broken link is a bug.

## Scope

**First slice:** inline term links in parsed criteria, reference panel with
related terms and search link, 21-term curated vocabulary, FIG. 03 hover/focus
zoom, outbound registry note.

**Later:** trial-term glossary (phase, status, arm, placebo), condition and
intervention chips linked to MeSH, saved terms, and a full glossary page. A
canvas graph is deliberately deferred: it adds visual noise without improving
the decision.

## Acceptance criteria

- A recognized term is keyboard-reachable, opens the panel, and returns focus
  on close.
- Unrecognized text is never split or linked.
- The panel is usable at 360 and 1280, in dark and light, without horizontal
  overflow.
- No page-level motion runs when `prefers-reduced-motion: reduce`.
- Every definition shows its source and the medical disclaimer.
- The trial text, source spans and safety wording are unchanged.

## ClinicalTrials.gov 403 note

Observed 2026-12-12: a clean browser session loads
`https://clinicaltrials.gov/study/NCT04164030` with the correct study title,
and `https://clinicaltrials.gov/api/v2/studies/NCT04164030` returns 200 JSON.
The static shell also returns 200. The 403 screenshot therefore comes from the
registry's edge/WAF or client-data request, not from TrialScope and not from a
missing record. The NIH "Websites Are Changing" banner is a separate site-wide
notice about terminology, not the cause. The product note should tell the
reader to wait and retry, and to use the NCT id if the link stays blocked.

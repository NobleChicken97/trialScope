# Data presentation: from search hit to trial brief

Status: **accepted 2026-12-12; implementation in progress.** The owner chose the
Trial brief cards with a compact-table toggle, and extractive/template
summaries (no generative model). This document records the research and the
agreed design for the search-results and trial-detail presentation. The visual
study is [desktop](../assets/result-card-study.png) and
[mobile](../assets/result-card-study-mobile.png).

## The problem

The current result card is honest but thin. It shows the title, status, phase,
conditions, a highlighted snippet, the ranking score and a technical
"why this result" table. It answers *what matched*; it does not answer:

- What kind of trial is this, and what is it testing?
- When did it run, how large was it, and where?
- What would I have to do, and what would I need to check?
- Which part of my query matched, and which part of the trial is relevant?
- What is missing from the registry record?

The trial sheet is better, but it is still a long prose block plus a
specification table. The reader has to assemble the brief themselves.

## What the data already supports

The search response is the bottleneck, not the stored record.

| Layer | Fields available today | Gap |
|---|---|---|
| `GET /api/v1/search` result | `nct_id`, `title`, `status`, `phase`, `conditions`, `snippet`, `score`, per-term explanation | No dates, enrollment, study type, countries, interventions, summary, criteria counts |
| `GET /api/v1/trial/{id}` record | `start_date`, `completion_date`, `last_update_date`, `enrollment`, `study_type`, `countries`, `conditions`, `interventions`, `arms`, `outcomes`, `summary`, `description`, `eligibility_text`, parsed `eligible_criteria`, `keywords`, MeSH terms | No sponsor, sites/cities, contacts, compensation, results |
| Index attributes | `start_date_days`, `enrollment`, `status`, `phase`, age, sex | Not exposed in the search payload |

The search handler already parses the full record for every hit to build the
snippet (`build_snippet` in `crates/server/src/search.rs`). Reusing that parse
to build a compact brief costs no extra record read and no index rebuild.

Example record, `NCT04164030`:

> Education and Exercise Program for Adults With Type 2 Diabetes. Unknown
> status. Interventional. 24 planned participants. Started 2019-08-26;
> completed 2021-07-30. United States. Behavioral interventions: nutrition
> education, occupational therapy, group yoga. 6 parsed criteria. The registry
> summary is three sentences; the description is longer.

## Research

- **Progressive disclosure.** Show the decision-critical facts first and put
  the full registry text behind a disclosure. NN/g's
  [progressive disclosure](https://www.nngroup.com/articles/progressive-disclosure/)
  pattern exists to prevent overload without hiding the detail.
- **Search-result anatomy.** A result needs a title, a short description, a
  source/identity line and a clear next action; metadata should be scannable,
  not a wall of text
  ([NN/g](https://www.nngroup.com/articles/anatomy-search-results-page/)).
- **One-sentence summaries work.** Semantic Scholar's
  [TLDR](https://www.semanticscholar.org/product/tldr) puts a single-sentence
  summary on the results page so a reader can decide whether to invest time.
- **Plain language is a registry requirement, not a style preference.**
  ClinicalTrials.gov's
  [plain-language guide](https://clinicaltrials.gov/submit-studies/prs-help/plain-language-guide-write-brief-summary)
  asks for short sentences, everyday words and bullet points. A summary layer
  that reorganises the registry text is aligned with the source guidance.
- **What patients look for.** Patient-facing guidance consistently lists the
  condition, eligibility, phase, location, study design (randomisation,
  blinding), time commitment, procedures, compensation/travel and contact
  details as the decision-critical facts. TrialScope has the first six today;
  it does not have reliable time-commitment, compensation, contact or site
  data.
- **Most finders stop at structured filters.** Carebox's own comparison says
  most trial finders filter condition, location, phase and other structured
  fields, while its differentiator is a proprietary eligibility index. That is
  the same opening TrialScope has: parsed criteria and explanations, not
  another filter form.

## Principles

1. **Key facts first.** A reader should be able to decide "is this worth
   opening?" without reading prose.
2. **Every value is traceable.** Facts come from the registry record or the
   parsed criteria. Missing values say "Not reported"; nothing is inferred.
3. **Extract, do not invent.** Summaries are extractive or template-built from
   registry fields. No generative medical claims.
4. **One record, three densities.** Brief (default), Compact (table), and the
   full trial sheet. The data model is shared.
5. **Highlight, do not shout.** Query terms get a restrained mark; status and
   verdict use text plus a glyph, never colour alone.
6. **Safety is part of the layout.** The "may be eligible based on the
   information provided" wording and unknown criteria stay visible.

## Proposed card anatomy

```
[rank] [NCT ID]                         [status] [phase] [study type]
Title with matched terms marked
One-sentence brief (template or first registry sentence, cleaned)
Started [date] · Completed [date] · Enrollment [n] · [country]
[condition] [intervention] [+N]
WHY IT MATCHED
… snippet with <mark>… · matched in title / summary / criteria
[criteria parsed: n] [age/sex on the trial sheet]
[View trial brief] [Compare] [Copy link] [ClinicalTrials.gov ↗]
```

The card is an editorial entry, not a boxed widget: hairline rules, a rank
gutter, mono metadata, and one magenta marker (the match rule). The visual
study is in [the desktop mockup](../assets/result-card-study.png).

### Field mapping

| Display | Source | Fallback |
|---|---|---|
| Title | `brief_title` (fallback `official_title`) | "Untitled registry record" |
| Status | `status` | "Not reported" |
| Phase | `phase` | "Not reported" (render `NA` as "Not applicable") |
| Study type | `study_type` | omit |
| Started / completed | `start_date`, `completion_date` (month precision when day absent) | "Not reported" |
| Enrollment | `enrollment` | "Not reported" |
| Location | `countries` (max 2 + count) | "Not reported" |
| Conditions | `conditions` (deduped, max 3) | omit |
| Interventions | `interventions[].name` (deduped, max 2) | omit |
| Summary | template from the fields above; optionally the first cleaned registry sentence | omit the sentence, keep the template |
| Why it matched | `snippet` plus matched-field labels | hide the block |
| Eligibility preview | parsed criteria counts, age/sex, low-confidence count | "No parsed criteria" |
| Dates | absolute ISO-derived label; relative only when unambiguous | "Not reported" |

### Summary contract

The default brief is a template, not a generated paragraph:

> **A {phase} {study_type} trial for {conditions}.** {Status sentence}
> {Enrollment} planned participants; {start sentence}; {countries}.

Example:

> **A phase 2 interventional trial for type 2 diabetes.** Recruiting; 240
> planned participants; starts March 2026; 3 countries.

If the registry `summary` is clean and short, show it as a labelled
"Registry summary" after the template, truncated at a sentence boundary. Never
merge registry prose into the template without a label.

### Sanitisation rules

- Strip HTML tags and decode entities; collapse runs of whitespace and
  newlines.
- Drop registry boilerplate ("Not provided", "No longer available", empty
  placeholders).
- Deduplicate conditions and interventions case-insensitively; preserve the
  registry spelling of the first occurrence.
- Truncate at a sentence boundary, not a fixed character count; append an
  ellipsis only when text was removed.
- Normalise dates to `YYYY-MM-DD`, `YYYY-MM` or `YYYY` and display the same
  precision the registry gave.
- Normalise status and phase labels for display, but keep the raw value in the
  API.
- Cap chips and add "+N more"; never let a long intervention name break the
  layout.
- Highlight query terms only by wrapping text nodes in `<mark>`; never inject
  HTML from the query or the record.

## Trial sheet

The detail view becomes a structured brief before the raw registry text:

1. **At a glance** — status, phase, study type, enrollment, start/completion,
   countries, last update, registry snapshot.
2. **What is being studied** — conditions, interventions, arms (label, type,
   one-line description).
3. **Who can join** — age, sex, healthy volunteers, parsed criteria grouped by
   inclusion/exclusion, confidence and source span; unknown criteria called out.
4. **What is measured** — primary and secondary outcomes with measure and time
   frame, truncated descriptions behind a disclosure.
5. **Where and when** — countries (and sites when ingested), dates.
6. **Registry text** — the full summary, description and eligibility text,
   collapsed by default, with the source link and snapshot date.

In Match mode the same sheet leads with the verdict and the criteria counts;
the criteria list carries satisfied/violated/unknown glyphs and the source
sentence. The mockup shows the card variant.

## Views and options

- **Brief** (default): the card above.
- **Compact**: a dense table for researchers — rank, trial, status, phase,
  start, enrollment, conditions, criteria count. Sortable and keyboard
  navigable.
- **Table**: optional full-width comparison of selected trials; defer until
  the brief is shipped.
- **Filters**: add study type, healthy volunteers, start year and "has parsed
  criteria" once the API supports them. Keep the existing status/phase/age/sex/
  country filters.
- **Actions**: view brief, compare (later), copy link, registry link, export.

## API and data changes

Phase P0 needs no reindex:

- Extend `SearchResult` with a `brief` object built from the record that
  `build_snippet` already reads: dates, enrollment, study type, countries,
  interventions, cleaned summary, criteria counts, age/sex, last update.
- Add the same fields to the OpenAPI schema and the TypeScript `SearchResult`
  type.
- Keep the response backward-compatible; clients that ignore `brief` still
  work.
- Add contract tests for missing fields, long summaries and HTML entities.

Phase P2 needs ingestion and a rebuild:

- Sponsor, site cities/countries, central contacts, results, compensation and
  time commitment where the registry provides them.
- A completeness score per record so the UI can say what is missing.

Phase P3, optional:

- LLM summaries only with sentence-level citations, an evaluation set, a
  visible "generated" label, and an off-by-default flag. The current parser
  labels are already LLM-proxy labels; adding unmeasured generation would
  weaken the project's central claim.

## Delivery plan

| Phase | Scope | Exit |
|---|---|---|
| P0 | `brief` in the search API; Brief card; trial-sheet brief block; highlight title/snippet; missing-value labels | 292+ tests green; axe clean; 360/1280; no raw HTML injection |
| P1 | Compact table view; criteria preview in cards; match card unification | view toggle works; keyboard and screen-reader labels; sort preserved |
| P2 | Ingestion enrichment (sponsor, sites, contacts, results, compensation) | rebuild and API contract; documented missing fields |
| P3 | Optional cited summaries | evaluation report; off by default |

## Acceptance criteria

- Every result card shows a one-sentence brief and at least four key facts, or
  explicitly says "Not reported".
- Query terms are marked in the title and the matched snippet; no HTML from the
  query or record is executed.
- The card is readable at 360px with no horizontal overflow, and the fact grid
  collapses to two columns.
- Status, phase and verdict are not colour-only.
- The full registry text remains available in the trial sheet, with its source
  link and snapshot date.
- Every displayed number traces to the record; the claims checker still passes.
- No profile or health text enters the URL path, server logs or analytics.

## Decisions (2026-12-12)

1. Default density is **Brief**, with **Compact** available and remembered
   locally. The compact table is part of the first implementation.
2. Summaries are **extractive/template** for this phase. A generative layer is
   deferred until it has sentence-level citations, a visible label and an
   evaluation set.
3. Patient-facing fields that need a clinical reviewer (time commitment,
   compensation, contact) stay out of the first implementation.
4. Sponsor, sites and results are a later ingestion wave, not part of the
   first card.

## Remaining questions

1. Which patient-facing fields need a clinical reviewer before launch, and who
   is that reviewer?
2. Do we add sponsor and sites in the same ingestion wave, or wait for a second
   data refresh?
3. Should the compact view be the default for returning users who chose it, or
   reset per session? The current plan remembers it locally.

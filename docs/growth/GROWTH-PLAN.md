# TrialScope growth plan

> Note (2026-12-28): live hosting is paused (cloud credits expired; the AWS
> stack was removed and `trialscope.noblechicken.me` is offline). References
> below to the live site describe the target state for a relaunch; until a new
> deployment target is chosen, run locally (`make local`,
> `docs/runbooks/local-testing.md`) and do not publish links to the dead site.

Status: **G0 started 2026-12-12; re-evaluated by court 2026-12-13.** This
document is the re-evaluation of the programme after the design, motion and SEO
pass. It does not replace [the roadmap](../ROADMAP.md); it adds the growth
track and states what the evidence now supports.

## Decision summary

1. **The eligibility bar is met, not pending.** F1 0.1710 with a 4.54%
   false-exclusion rate on TREC-PM 2019 clears the pre-registered bar of
   F1 >= 0.15 and <= 5% (`README.md`, `docs/benchmarks/eligibility-trec-pm.md`).
   That collection grades topical relevance (Definitely/Partially Relevant),
   not clinical eligibility, so the result supports ranking and explanation,
   not a medical decision.
2. **The long-query gap is real, but not the next major investment.** Short
   queries meet the 40 ms p95 target; long natural-language queries measure
   p95 95.1-120.2 ms at 615,411 studies (`docs/logs/CP-SERVING.md`). A
   2026-12-13 court found the case for spending the next cycle there
   **guilty, 6-0**, because there is no measured demand and the hosting cost is
   unpriced. Its conditions: measure real query shapes, price the deploy, and
   publish per-class targets
   ([verdict](../research/COURT-FULL-REGISTRY-2026-12-13.md)).
3. **Product/growth/measurement is the next major wave.** The product is live
   with no product analytics, no accounts and no acquisition measurement. That
   is the evidence gap that decides whether full-registry serving or
   patient-facing content is worth its cost. Growth is not a parallel
   afterthought; it is the next cycle.
4. **The first audience is technical, not patients.** The differentiator is
   transparency: criterion-level verdicts, explanations, and published
   measurements that include losses. Builders and researchers can evaluate that
   claim today. Patient-facing acquisition is subject to the YMYL and safety
   constraints in this document and should follow a clinical review, not precede
   it.

## What is true now

| Capability | Evidence | Growth implication |
|---|---|---|
| Live HTTPS site and API | `https://trialscope.noblechicken.me/`, `/api/v1/stats` returns 200 | A launch can point at a working product |
| Demo corpus | 9,000 studies, snapshot 2026-12-06, index v3 | Fast enough to demo; not the full registry |
| Search quality | TREC CT 2021 nDCG@10 0.4349 vs Lucene 0.3644, +0.0706 [0.027, 0.115], p=0.0024 | A publishable, defensible result |
| Eligibility | F1 0.1710, false exclusion 4.54%, bar met | Strong enough to explain, too weak to advise |
| Full-registry latency | long-query p95 95.1-120.2 ms, target 40 ms | Do not promise full-registry speed yet |
| Public identity | README says `browsPriv`; UI says TrialScope | Storefront is inconsistent; fix first |
| Discoverability | Hash URLs, no OG image, no sitemap before 2026-12-12 | Fixed by the T9/SEO pass; submit and measure |
| Measurement | No product analytics | Cannot compute activation or retention yet |

## Positioning

**One line:** TrialScope is a clinical-trial search and eligibility explainer
that shows the exact criterion behind every verdict and publishes its own
measured accuracy, including where it loses.

**What it is not:** a medical device, a diagnosis, a recruitment service, or a
claim that a person is eligible. The safety statement stays on every page.

**Why it is different:** most patient-facing finders filter the structured
fields of ClinicalTrials.gov (condition, phase, status, location). TrialScope
parses the free-text inclusion and exclusion criteria, shows which criteria are
satisfied, violated or unknown, and links each verdict to the source sentence.
That is a transparency product, not a matching funnel.

## Audiences, in order

1. **Search and NLP builders, and technical evaluators.** They can read the
   benchmark pages, run the repo, and judge the claims. They are the launch
   audience and the source of credible feedback.
2. **Clinical-trial researchers and research staff.** They care about criterion
   parsing, unknown handling, and where the parser fails. They can spot
   overclaiming quickly.
3. **Patient advocates and navigators.** They can use the explanations as a
   reading aid, but only after the safety and review work in this plan.
4. **Patients and caregivers.** Long-term audience. YMYL: no acquisition push
   until there is a named reviewer, an editorial policy, and a reviewed
   explanation of limitations.

## Funnel and the event model

```
Discover -> Understand -> Search -> Evaluate -> Share / Return
```

The first instrumented funnel should answer five questions without collecting
health data:

| Event | Allowed fields | Never collected |
|---|---|---|
| `search_submitted` | query length bucket, filter count, result-count bucket | query text, IP, user id |
| `trial_opened` | route, NCT ID, rank bucket | profile fields |
| `match_submitted` | criterion count, verdict counts | any profile value or free text |
| `share_copied` | surface (`search`, `trial`, `match`) | copied content |
| `outbound_registry_click` | NCT ID, surface | referrer with query string |

Implementation decision is still open: a first-party aggregate endpoint, or
CloudFront logs with query strings stripped. Either way: no cookies, no IP
storage, no third-party tag that can see a search query. This is a safety rule,
not a preference (`docs/safety.md`).

## Growth waves

### G0 - Storefront and measurement readiness (started)

- Lead the README with TrialScope, add the live URL, a screenshot, and a
  two-sentence "what to try first". Keep every number traceable.
- Ship the T9/SEO pass: clean URLs, canonical, OG/Twitter cards, sitemap,
  robots, icon set, per-route metadata.
- Verify the site in Google Search Console and Bing Webmaster Tools (owner
  action; requires the account holder).
- Decide the event transport above before adding any UI that emits events.
- Write the launch kit: copy, screenshots, FAQ, and answers to likely hostile
  questions ("is this medical advice?", "how accurate is it?", "why only 9,000
  trials?").

Exit: README and site tell the same story; Search Console sees the sitemap;
no tracker can observe a query or profile.

### G1 - Shareable loop

- Encode search query and filters in the URL so a result page can be sent to
  someone else; keep the default route clean.
- Add "Copy link" on a trial and on a result set, with a visible copied state.
- Make the eligibility summary shareable and printable with the safety wording
  and the source criteria attached. No profile text in the URL.
- Add local-only saved searches (localStorage), clearly labelled as on-device.

Exit: a shared link reproduces the same result set or trial; copy actions are
measurable; no personal data leaves the browser.

### G2 - Indexable trust content

- `/method`: how ingestion, BM25F, Block-Max WAND and the criterion parser work;
  what is measured, what is not, and where the system loses.
- A short guide to reading inclusion/exclusion criteria, written as education,
  with a named author, a reviewed date, sources, and the medical disclaimer.
- Only after clinical review: condition-level landing pages that link into live
  searches. No generated medical advice, no "find your cure" copy.

Exit: every indexable page has a named author, a date, sources, and a
disclaimer; Search Console shows impressions without a safety incident.

### G3 - Launch to the technical audience

- Show HN / GitHub / LinkedIn / relevant newsletters, using measured claims and
  a "where it loses" section. No patient-data solicitation.
- Directories and trial-tool lists that accept independent projects.
- A short demo video and three screenshots, dark and light, 1280 and 360.

Exit: first 100 external sessions, at least 10 pieces of substantive feedback,
and a list of the first three things users misunderstood.

### G4 - Retention and the full-registry decision

- Five short interviews with researchers, advocates or builders.
- If returning use is real, add saved searches with optional email alerts
  (requires a backend and a privacy review).
- Decide whether full-registry serving justifies its ~2 GB memory cost based on
  actual demand, not ambition. Until then, keep the 9,000-study demo clearly
  labelled.

Exit: a written decision with usage evidence, not a preference.

## Metrics

Leading: external sessions, searches per session, trial opens per search,
match submissions, share-copy events, GitHub stars and inbound links.

Lagging: returning sessions, organic impressions and clicks, referrals,
substantive feedback, and interviews completed.

Guardrails: p95 latency, error rate, zero privacy incidents, zero pages that
claim clinical validity, and zero profile text in logs or analytics.

Ninety-day targets, deliberately modest: 500 qualified sessions, 50 returning,
25 pieces of feedback, 10 inbound links, 5 interviews. A portfolio project that
claims more than it can measure is the failure mode this plan exists to avoid.

## Guardrails (non-negotiable)

- Never say a person is eligible. Use "may be eligible based on the information
  provided", and show unknown criteria as unknown.
- No diagnosis, treatment recommendation, or enrollment promise.
- No profile or health text in URLs, logs, analytics, or error reports.
- Health content is YMYL: named author, reviewed date, sources, limitations, and
  a visible disclaimer. No unreviewed generated medical content.
- Every headline number traces to `docs/benchmarks/summary.md`; the claims
  checker runs before every push.
- External posting, email, and account creation are owner-approved actions.

## 30 / 60 / 90

| Window | Focus | Done means |
|---|---|---|
| Days 1-30 | G0 and G1 | Storefront consistent, sitemap submitted, shareable links, event decision |
| Days 31-60 | G2 and launch prep | Method page and criteria guide live, launch kit reviewed, 5 interviews booked |
| Days 61-90 | G3 and G4 decision | Launch executed with approval, feedback triaged, full-registry decision written |

## Open decisions for the owner

1. Analytics transport: first-party aggregate endpoint or CloudFront logs.
2. Who reviews the patient-facing content (a clinician, a research nurse, or a
   patient advocate), and whether that review is in scope for this project.
3. Whether the public name becomes TrialScope everywhere (repo title, README,
   docs) or remains a product name over the browsPriv engine.
4. Whether to fund the ~2 GB instance for full-registry serving before user
   evidence exists.

Until these are answered, the plan proceeds with the technical audience, the
9,000-study demo, and no patient-data collection.

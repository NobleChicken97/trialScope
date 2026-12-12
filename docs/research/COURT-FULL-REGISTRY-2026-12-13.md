# Court: full-registry latency as the next major investment

Date: 2026-12-13. Jury: 6 (quick trial), seed 726717. Verdict: **GUILTY, 6-0**.

The proposition on trial was: *TrialScope should make full-registry serving
(615,411 studies, long natural-language queries at p95 <= 40 ms) its next
major investment, ahead of product/growth work and clinical validation.*

## Verdict

**GUILTY, 6 to 0.** The case fails as stated: it should not go ahead the way it
was described.

| Juror | Vote | Deciding reason (abridged) |
|---|---|---|
| The First-Time Customer | GUILTY | A user cannot feel 120 ms vs 40 ms; coverage (615k vs 9k) is what they notice, and its server cost is unpriced. |
| The Investor | GUILTY | Next major spend would optimize one query class with zero usage measurement and an unpriced hosting bill. |
| The Retired Judge | GUILTY | The load-bearing premise, that long-query latency deserves the next cycle, appears as a measured gap plus an assumed need. |
| The Parent | GUILTY | A solo builder's months should not chase a self-imposed line for a query class nobody has shown is typed. |
| The Competitor | GUILTY | The retention and trust surface (analytics, alerts, saved searches, reviewed content) stays empty while latency is optimized. |
| The Accountant | GUILTY | Neither side of the ledger is priced: no instance cost, no usage figure for the query class. |

## Charges that stuck

1. **No measured demand.** There is no product analytics; nothing shows long
   natural-language queries are issued, or that 95-120 ms harms anyone.
2. **Unpriced hosting.** The full registry needs ~2.06 GB idle; a 1 GB instance
   cannot serve it, and a larger instance is not priced against the ~10 USD
   monthly alarm.
3. **Self-imposed target.** The 40 ms bar is self-imposed, so clearing it does
   not by itself demonstrate a user benefit.

## What the defense got right

- It is the only branch with a diagnosed cause (61k-196k documents fully
  scored per long query) and a stopping condition.
- The miss is public in the README, so it is a credibility debt against the
  project's measured-transparency claim.
- The retrieval quality result needs more than 9,000 studies to mean much.

## Conditions for acquittal

1. Add query logging and publish what share of real searches are long
   natural-language queries, with abandonment evidence.
2. Price the deploy: one named instance, its monthly cost, and whether it fits
   the ~10 USD/month alarm.
3. Rewrite the proposition and README around per-class targets, stating the
   measured long-query miss instead of one 40 ms promise.

## Sentence

> The diagnosis is sound, but the case asks for a cycle before it has evidence.
> Log queries, price the server, publish per-class targets; if long queries
> prove common, ship the 615k index as a priced, bounded deliverable -
> coverage people notice, not milliseconds ahead of everything.

## What this changes in the plan

- Product/growth/measurement becomes the next major wave, not full-registry
  latency.
- Add privacy-safe query-shape measurement now: length buckets only, no query
  text, no IP, no profile.
- Price the full-registry option before proposing it again.
- Keep the measured long-query miss in the README, but state per-class targets.
- The long-query research report is an input to a later, evidence-triggered
  decision, not a green light.

The full trial (openings, rebuttals, every juror vote, judgment) was run with
the `court` skill on 2026-12-13.

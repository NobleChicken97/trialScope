# TrialScope launch kit

> Note (2026-12-28): live hosting is paused (cloud credits expired; the AWS
> stack was removed and `trialscope.noblechicken.me` is offline). Do not post
> or submit the live links in this kit until a new deployment target exists;
> the product runs locally (`make local`, `docs/runbooks/local-testing.md`).

Prepared 2026-12-12. **Nothing in this file may be posted outside the repository
without the owner's explicit approval.** External posting, account creation and
email are owner actions.

Companion: [GROWTH-PLAN.md](GROWTH-PLAN.md). Every number below is traceable to
[docs/benchmarks/summary.md](../benchmarks/summary.md); re-run
`scripts/claims_check.py` before publishing.

## One-liner

TrialScope is a clinical-trial search and eligibility explainer that shows the
exact criterion behind every verdict and publishes its own measured accuracy,
including where it loses.

## Short description (160 characters)

Search 9,000 public ClinicalTrials.gov studies and see which eligibility
criteria a de-identified profile satisfies, violates or leaves unknown.

## Repository description

From-scratch clinical-trial search and criterion-level eligibility engine over
ClinicalTrials.gov. Rust BM25F + Block-Max WAND, React frontend, measured
benchmarks that include the losses.

Suggested topics: `search-engine`, `information-retrieval`, `bm25`,
`clinical-trials`, `rust`, `react`, `nlp`, `eligibility`, `open-source`.

## Show HN draft

**Title:** Show HN: TrialScope - clinical trial search with criterion-level explanations

**Body:**

I built a search engine and eligibility parser over ClinicalTrials.gov from
scratch, mostly to see whether a small system could be both fast and honest
about its limits.

The live demo indexes 9,000 studies. Search is BM25F with Block-Max WAND in
Rust; the UI shows the ranked studies and, for a de-identified profile, parses
each trial's inclusion/exclusion text into criteria and marks them satisfied,
violated or unknown with the source sentence attached.

Two measured results: on TREC CT 2021 the shipped system scores nDCG@10 0.4349
versus Lucene 0.3644 (+0.0706 [0.027, 0.115], p=0.0024). On TREC-PM 2019 the
eligibility ranker reaches F1 0.1710 at a 4.54% false-exclusion rate against a
pre-registered bar of 0.15 and 5%. The caveat matters: those TREC-PM grades are
topical relevance, not clinical eligibility, so this is not a medical device or
medical advice.

The full registry (615,411 studies) is built and measured but not deployed: it
needs about 2 GB of RAM, and long natural-language queries still miss the 40 ms
p95 target (95-120 ms). The demo is fast (p95 8 ms at 9,000 studies).

I would value feedback on three things: whether the criterion explanations are
readable, where the ranking loses, and what would make the safety framing
clearer. The code and every benchmark, including the negative results, are in
the repo.

**First comment (post immediately):**

Two implementation notes. The parser is rule-based with calibrated confidence;
on LLM-proxy labels the criterion-type macro F1 is 0.778/0.789 and negation
accuracy is 96.0-96.4%, but the condition slot recall is 0.49, which is the
weakest part. The eligibility verdict is deliberately conservative: it
suppresses exclusions it cannot ground, which protects against false exclusion
but costs recall. If you try a profile and a criterion looks wrong, the source
span is right there; that is the most useful bug report.

## LinkedIn draft

I shipped TrialScope: a from-scratch clinical-trial search and eligibility
explainer over public ClinicalTrials.gov data.

The interesting part was not the demo. It was learning to publish the numbers
that go against the product: a 40 ms latency target met for short queries and
missed for long ones, an eligibility ranker that clears its bar only because
the bar is about ranking, not clinical validity, and a parser whose weakest
slot is condition recall.

Three things I would repeat: measure before claiming, put the safety statement
in the product rather than the footer, and treat design as part of credibility,
not decoration.

Live demo and benchmarks: https://trialscope.noblechicken.me/

## Directory blurb

TrialScope is an independent, open-source clinical-trial search tool. It indexes
public ClinicalTrials.gov records, parses inclusion and exclusion criteria, and
shows which criteria a de-identified profile satisfies, violates or leaves
unknown, with source sentences. It is educational, not medical advice, and it
publishes its measured accuracy and failure cases.

## FAQ for launch threads

**Is this medical advice?**
No. It is an informational and educational project, not a medical device. It
does not diagnose, treat, or decide eligibility. A trial site and a clinician
make those decisions.

**Can it tell me whether I am eligible?**
No. It can show which criteria appear satisfied, violated, or unknown from the
information provided. Unknown is a real answer, and often the most useful one.

**Why only 9,000 trials?**
The demo is sized to the free-tier budget. The full registry build of 615,411
studies exists and is measured, but it needs about 2 GB of memory to serve and
its long-query latency is not at target yet. Shipping a slow full registry would
be worse than shipping a fast sample with an honest label.

**How accurate is it?**
The parser's criterion-type macro F1 is 0.778/0.789 on LLM-proxy labels, with
96.0-96.4% negation accuracy and 0.49 condition-slot recall. The patient-to-trial
ranker reaches F1 0.1710 at a 4.54% false-exclusion rate on TREC-PM 2019
relevance grades. Those are research measurements, not clinical validation.

**What happens to the profile I type?**
No account is required. The API does not log profile text. Do not enter names,
contact details, or other identifying information. Use a de-identified
description.

**Is it open source?**
The code is MIT licensed. Data and model licenses are recorded in `ATTRIBUTION`.

**Why does the design look like this?**
The product is about reading dense criteria, so the interface is editorial:
large type for the claim, mono labels for metadata, and technical schematics
that show the pipeline and the verdict path instead of hiding it.

## Screenshot checklist

Capture after the T9/SEO build is deployed, at 1280x800 unless stated:

- [ ] Search home, dark, hero and stat band visible.
- [ ] Search results with a query and the filter rail.
- [ ] Trial sheet with the criteria schematic and source spans.
- [ ] Match page with a de-identified example profile and mixed verdicts.
- [ ] About page with the measured table.
- [ ] Mobile 360x800 search home.
- [ ] Light theme home.
- [ ] Social card (`og-image.png`) rendered by a validator.

Store them under `docs/assets/` only if they contain no personal data.

## Launch sequence

**Before launch (owner):**

- [ ] Verify the domain in Google Search Console and Bing Webmaster Tools.
- [ ] Submit `https://trialscope.noblechicken.me/sitemap.xml`.
- [ ] Check the social card in a validator and in a private message preview.
- [ ] Confirm `robots.txt` allows the site and disallows `/api/`.
- [ ] Re-run `scripts/claims_check.py` and the docs link check.
- [ ] Read the safety page once more as a skeptical stranger.

**Day 0 (owner approval):**

- [ ] Publish the Show HN post and the first comment together.
- [ ] Publish the LinkedIn post without tagging patients or patient groups.
- [ ] Update the GitHub repository description and topics.

**Days 1-7:**

- [ ] Answer technical questions with measurements, not adjectives.
- [ ] Log misunderstandings and wrong explanations through the
      "Wrong criterion or verdict" issue template, without copying any user's
      health details into the tracker.
- [ ] Do not argue with "this is not medical advice"; agree and point to the
      safety page.

**Do not:**

- Post in patient communities without a clinical reviewer and owner approval.
- Solicit health details in comments or direct messages.
- Use alt accounts, vote rings, or astroturfing.
- Promise eligibility, enrollment, or a cure.
- Quote a number that is not in the benchmark summary.

## What success looks like

First 30 days: 100 external sessions, 10 substantive feedback items, at least
three concrete explanation or ranking bugs filed, and a short list of what
users misunderstood. Stars and upvotes are not the metric; corrected
misunderstandings are.

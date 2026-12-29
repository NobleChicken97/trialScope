# TrialScope manager showcase kit

Prepared for the author (incoming tech intern at Eli Lilly India) to present
TrialScope to their manager. This is a live, local demo kit, not a slide deck:
run the real stack, click the real flows, and volunteer the limitations before
being asked.

Hosting is paused and the old hosted demo is offline — see
[Dead-link warning](#dead-link-warning) before sharing any URL. The supported
demo is the localhost stack (`make local`).

Every benchmark number in this kit is copied verbatim from the headline table
in [README.md](../README.md#headline-numbers), which is traceable to
[benchmarks/summary.md](benchmarks/summary.md) and enforced by
`scripts/claims_check.py`. Every other numeric claim carries an external URL
inline. No invented benchmarks.

## The story (one paragraph)

ClinicalTrials.gov hands eligibility back as one free-text
`eligibilityCriteria` blob with no per-criterion explanation of a verdict
([API v2 example query](https://clinicaltrials.gov/api/v2/studies?query.cond=type%202%20diabetes&filter.overallStatus=RECRUITING&pageSize=1&fields=NCTId,BriefTitle,EligibilityCriteria),
[API docs](https://clinicaltrials.gov/data-api/api)), and sponsor finders such
as Lilly's public finder ([trials.lilly.com](https://trials.lilly.com/en-US/find),
[trial page example](https://trials.lilly.com/en-US/trial/664295)) are
Lilly-only online funnels built on filters and a "Match To A Trial"
questionnaire; TrialScope is a from-scratch, cross-sponsor search and
eligibility engine over the public registry that parses each trial's criteria
into structured rules, matches a de-identified profile locally, and shows the
exact sentence behind every satisfied, violated or unknown verdict over a
9,000-study demo corpus from the 2026-12-06 snapshot — which matters to a
pharma-tech organisation because enrolment failure is expensive (ASPE 2025
reports 30% of 2011-2021 trials suspended or terminated for missing enrolment
targets, [ASPE report](https://aspe.hhs.gov/sites/default/files/documents/32f96e701a972323b4a21f99d36730ab/Empowering-Patients-%20through-Clinical-Trials-%203.13.25_clean.pdf)),
most criteria are complex enough to defeat keyword matching (~85% of criteria
were complex in one analysis, [PMC3041539](https://pmc.ncbi.nlm.nih.gov/articles/PMC3041539/)),
and Lilly India is publicly investing in exactly this kind of capability
(LCCI Hyderabad, automation/AI/software product engineering,
[careers.lilly.com](https://careers.lilly.com/us/en/hyderabad-india),
[The Hindu](https://www.thehindu.com/news/cities/Hyderabad/eli-lilly-setting-up-gcc-in-hyderabad-to-hire-over-1000-people/article69081524.ece)).

Positioning rule for the meeting: use Lilly's public finder as a respectful
benchmark — never "your site is broken". Differentiate only on cross-sponsor
scope, per-criterion traceability, and local-only matching. The same restraint
applies to the field: Antidote "Match Me" states it uses proprietary algorithms
([antidote.me](https://antidote.me/blog/the-importance-of-structured-data-for-clinical-trial-search)),
CenterWatch is browse-only listings
([centerwatch.com](https://www.centerwatch.com/clinical-trials/listings)), and
IQVIA Patient Finder is sponsor/site-facing
([iqvia.com](https://www.iqvia.com/library/fact-sheets/iqvia-patient-finder-solution)).

## The 15-minute run-of-show

Demo only what was rehearsed on the exact build being shown. Never run an
unscripted query or an improvised profile live, and never say "you qualify" —
the product wording is "may be eligible based on the information provided"
(see [safety.md](safety.md)).

| Time | Beat | Exact clicks / queries |
|---|---|---|
| 0:00–1:30 | Opener: the raw-criteria problem | Show one trial's source eligibility text (the example API query above if online, otherwise the trial-sheet source text in beat 3). Read one inclusion sentence aloud and ask: "which part of this sentence did a keyword search just match?" |
| 1:30–4:00 | Live search + ranking explanation | At <http://127.0.0.1:3000> type exactly `diabetes` and submit. Point at the result list, then open the ranking explanation on a result and walk through why it ranked there. |
| 4:00–6:00 | Trial sheet | Open a result's trial sheet (or search the rehearsed known-good trial `NCT04164030`). Show the layout schematic, then parsed inclusion/exclusion criteria beside the source text sentence by sentence. |
| 6:00–9:00 | Match with the sample profile | Open <http://127.0.0.1:3000/match> and click **Use a sample profile** (see the note below), then run the match. Read the satisfied, violated and unknown groups criterion by criterion. |
| 9:00–10:30 | Privacy proof in DevTools | Open DevTools → Network, clear it, run the same match again. Show requests going only to the same-origin `/api` on `127.0.0.1:3000` (proxied to the API on `127.0.0.1:8080`), with no external host carrying profile text. |
| 10:30–12:00 | `/info` numbers — only after searching | Open <http://127.0.0.1:3000/info> **after** the beats above. Warn the room first: on a fresh server these stats start empty and accumulate from requests the server has handled, so this page is deliberately shown last. |
| 12:00–13:30 | Volunteer the limitations | Use the exact framing lines in [Volunteer these limitations](#volunteer-these-limitations). Do not wait for questions. |
| 13:30–15:00 | Close with one concrete ask | One ask, written down before the meeting (see below). Thank the manager, stop demoing, take questions. |

Sample-profile note: UI polish is in flight in a separate change (another
worker owns `web/src` concurrently), and the **Use a sample profile** button
lands with that work. Until it is in the build being shown, type the rehearsed
de-identified sample profile verbatim instead, and say plainly that the
one-click sample profile is pending that separate commit. Do not improvise a
profile in the room.

Close with one concrete ask — pick exactly one before the meeting and write it
on the checklist. Example wording: "My one ask today: may I take the CTRI
adapter spike (roadmap only, see Q&A) as my first next step, or would you
rather I prioritise parser coverage first?" One ask, not a list.

### Exact local commands

Run from the repository root in WSL2 Ubuntu (`/root/projects/trialscope`).
Prerequisites and data directories: [README.md Run locally](../README.md#run-locally)
and [runbooks/local-testing.md](runbooks/local-testing.md).

```sh
make local-smoke   # second terminal, before the demo: start, smoke, stop; non-zero on failure
make local         # keep running for the demo: web http://127.0.0.1:3000, API http://127.0.0.1:8080
```

- Web: <http://127.0.0.1:3000> (routes `/`, `/match`, `/about`, `/info`, `/glossary`).
- API: <http://127.0.0.1:8080> (`/healthz`, `/api/v1/stats`, `/api/v1/search?q=diabetes`, `/api/v1/trial/{id}`), also proxied at `/api/*` on port 3000.
- Everything binds `127.0.0.1` only; `Ctrl-C` stops both processes. No secrets and no network access at runtime.

Use `make local-smoke`, never the bare production smoke script, while hosting
is paused (its default base is the offline production origin; see
[runbooks/local-testing.md](runbooks/local-testing.md)).

### Pre-demo checklist

- [ ] Build present: `web/dist` and the server binary exist (run `make local-build` first if either is missing).
- [ ] `make local-smoke` passed in the second terminal; `make local` is the terminal left running.
- [ ] Warm searches done on the exact build to be shown: search `diabetes`, open a trial sheet, run the sample-profile match end to end once — then check `/info` (it only has numbers after real requests).
- [ ] Second terminal open for logs and a restart, with the `Ctrl-C` stop plan known.
- [ ] Save point recorded: note the commit being demoed (`git rev-parse --short HEAD`) and confirm that commit is the tagged save point. If it is not tagged, resolve that before the meeting — do not tag untested code during prep.
- [ ] Screenshots captured for every state in [Assets](#assets) and a short recorded clip backup made and played back once offline.
- [ ] DevTools Network tab rehearsed (open, clear, re-run match) and the sample profile text is de-identified and rehearsed verbatim — no real person's details, ever.
- [ ] No slide, note or chat message contains the offline hosted URL as a demo link (see [Dead-link warning](#dead-link-warning)).
- [ ] The one concrete ask for the close is written down.

### Offline fallback steps

1. **Stack will not start or a port is busy:** use the troubleshooting table in [runbooks/local-testing.md](runbooks/local-testing.md) for at most a brief pause, then switch to the recorded clip and screenshots in the same beat order above. Narrate the steps you would have clicked.
2. **External sites unreachable:** skip the live registry/Lilly pages and use the captured stills. The local demo needs no network at runtime, so beats 2–6 continue unaffected.
3. **Sample-profile button absent in this build:** type the rehearsed sample profile verbatim, or show the captured match-results screenshot, and say the button is pending the separate UI-polish commit.
4. **`/info` still empty:** say stats accumulate per server run, run one search live, then revisit — or show the screenshot captured after warm searches.
5. **Never fall back** to the offline hosted URL, to unscripted queries, or to presenting numbers from memory. Fall back to the clip, the screenshots, and the README headline table.

## Three differentiated talking points

Every number below is copied verbatim from the
[README headline table](../README.md#headline-numbers).

### 1. Local-by-construction privacy

Matching happens on a localhost stack: everything binds `127.0.0.1` only with
no network access at runtime, the API does not log profile text, and profiles
exist only in memory for the duration of a request ([safety.md](safety.md)).
That is fast enough to be unobtrusive on the demo corpus — "9k sample: p50
0.3-4.1 ms, p95 max 8.0 ms (CP8)" and "102 MB RSS at 9k". A public sponsor
finder such as Lilly's ([trials.lilly.com](https://trials.lilly.com/en-US/find))
necessarily runs its questionnaire online; TrialScope's differentiator is that
the profile never has to leave the machine to get a criterion-level answer.

Say: "Show me a match request in DevTools — it only talks to this laptop."

### 2. Every verdict traceable to a sentence

The registry API returns criteria as one blob (see the story above); TrialScope
parses each criterion into structured rules and shows satisfied, violated and
unknown criteria beside the source sentence, with unknowns listed as unknown
rather than silently excluded. Measured parser quality (LLM-proxy labels, not
hand labels): "kind macro F1 0.778 / 0.789 (two independent annotators);
negation ~96%; condition recall 0.49; calibrated confidence ECE 0.013-0.022".
The honest weakness is inside that same row — condition recall 0.49 is the
weakest slot — and the interface says so instead of guessing.

Say: "Pick any verdict on screen and I can point at the sentence — and the
profile field — that produced it."

### 3. A from-scratch engine, measured against Lucene on TREC

The search engine (BM25F + Block-Max WAND over a compressed inverted index) is
written from scratch and benchmarked in the open, including where it loses.
Headline result: "nDCG@10 on TREC Clinical Trials 2021 (375,580 trials, 75
patient queries, 35,832 judgments)" — "0.4349 vs Lucene 0.3644 at matched
k1/b for the shipped system (+0.0706 [0.027, 0.115], p=0.0024)". The losses are
published with the wins: on the smaller judged collections the plain-BM25
comparison is "nfcorpus 0.3096 vs 0.3218; scifact 0.6715 vs 0.6789 (Porter
analysis)". Criterion-level, explained eligibility is the direction the field
is moving (TrialGPT does criterion-level LLM eligibility,
[Nature Communications 2024](https://www.nature.com/articles/s41467-024-53081-z));
TrialScope deliberately takes the deterministic-rules path and cites that work
as direction, not as validation of its own numbers.

Say: "One command reproduces the benchmark table, and the table includes the
rows where Lucene beats us."

## Volunteer these limitations

Say these out loud at 12:00–13:30, in this order, before questions:

- **Parser coverage; unparsed fallback.**
  "Some criteria the parser cannot handle confidently stay unknown, with the
  raw sentence still shown — we would rather say 'unknown' than guess. The
  weakest measured slot is condition recall at 0.49 (README headline table),
  so condition wording is where coverage work earns the most."
- **Demo corpus, not the registry.**
  "What you just saw is the 9,000-study demo corpus from the 2026-12-06
  snapshot, not the full registry. Full-registry behaviour is measured
  separately and I can walk through it in Q&A."
- **TREC relevance is not clinical eligibility.**
  "The accuracy bar is measured on TREC-PM relevance grades — Definitely
  Relevant versus the rest — which is topical ranking, not a clinical
  eligibility decision. Nobody should act on this output without the official
  registry entry and a clinician."
- **No EHR, no HIPAA claim.**
  "There is no EHR connection and no HIPAA or GxP compliance claim; it is not
  a medical device and not medical advice ([safety.md](safety.md)). Profiles
  are de-identified, in-memory only, and never logged."

## Likely manager Q&A

Short, honest answers. Numbers again verbatim from the README headline table.

**Where does the profile data go?**
Nowhere off this machine in the demo: the stack binds `127.0.0.1` only, needs
no network at runtime, profiles exist only in memory for the request and are
never written to logs, analytics, caches or disk, and users are warned not to
enter identifying information ([safety.md](safety.md), beat 5 in the
run-of-show). The Network-tab beat proves destinations; the logging policy is
the documented design above.

**Why rules instead of an LLM?**
Determinism, cost and hallucination risk. The engine library is deterministic
and does no network I/O, so the same profile and trial always produce the same
verdict with a sentence-level reason. Criterion-level LLM eligibility is a real
research direction ([TrialGPT, Nature Communications 2024](https://www.nature.com/articles/s41467-024-53081-z)),
but TrialScope's bet is that an auditable rule verdict a clinician can inspect
beats a fluent one nobody can reproduce — and the accuracy of that bet is
measured below rather than asserted.

**Does it scale to the full registry?**
Measured, not extrapolated (README headline table): at the serving index of
615,622 documents, "short queries p50 11.2-12.8 / p95 14.6-24.0 ms, target p95
<= 40 ms (met)", while "long natural-language queries p50 51.7-53.9 / p95
95.1-120.2 ms (median 100.1)" meet only the interim target — the 40 ms stretch
goal is **not met** for that class. Full-registry memory is also measured:
"server 2.06 GB idle" at that scale ("Store 888 MB, index 1.5 GB"), so a
1 GB instance cannot serve it. Say the losing half out loud.

**How accurate is the eligibility ranking, honestly?**
On TREC-PM 2019 patient-to-trial ranking (README headline table): "F1 0.1710
for Definitely-Relevant vs the rest at a 4.54% false-exclusion rate" against
the pre-registered "court bar: F1 >= 0.15 with <= 5%", "up from 0.0755 / 0.41%
for the rule verdict alone". False exclusion is treated as the worse error:
unknown criteria reduce confidence and are listed; they do not exclude. And
the grades are relevance, not clinical eligibility (see limitations).

**How would this deploy?**
It is not deployed right now: "Hosting paused 2026-12-28 (cloud credits
expired); cost of the next deployment target TBD" (README headline table).
The supported mode is local-first (`make local`); the deployment runbooks and
infrastructure remain in the repo for the next target
([runbooks/local-testing.md](runbooks/local-testing.md)). Do not promise a
hosted date in the meeting.

**What would you do next?**
Roadmap ideas, labelled as such — not claims. First, an adapter for India's
registry, CTRI ([ctri.nic.in](https://ctri.nic.in/Clinicaltrials/cont1.php)),
to widen coverage beyond the US registry. Second, parser coverage, starting
with the weakest slot already named above (condition recall 0.49). Third,
structured export of parsed criteria toward FHIR/CQL-style representations,
an active research direction ([PMC12099354](https://pmc.ncbi.nlm.nih.gov/articles/PMC12099354/))
this project has not implemented. The [launch kit](growth/LAUNCH-KIT.md)
records what may and may not be posted publicly about any of this.

## Assets

Tracked images that exist in the repository today:

- [web/public/og-image.png](../web/public/og-image.png) — the social card already shown at the top of the README.
- [docs/assets/result-card-study.png](assets/result-card-study.png) — tracked result-card capture.
- [docs/assets/result-card-study-mobile.png](assets/result-card-study-mobile.png) — tracked mobile result-card capture.
- Showcase captures (2026-12-29, from the local audits on the current build):
  [home](assets/showcase/home.png) (hero + Try chips) ·
  [search results](assets/showcase/search-results.png) ·
  [ranking explanation](assets/showcase/ranking-explanation.png) ·
  [trial sheet](assets/showcase/trial-sheet.png) ·
  [match empty state with sample-profile button](assets/showcase/match-empty.png) ·
  [match results](assets/showcase/match-results.png) ·
  [match print summary (print media)](assets/showcase/match-print.png) ·
  [/info stats](assets/showcase/info-stats.png) ·
  [about](assets/showcase/about.png).

Audit screenshots in `qa-shots/` are **not** tracked: they are gitignored,
regenerated locally by the audit scripts below, and must never be linked as if
committed. The copies under `docs/assets/showcase/` above are the tracked
exports of those audit captures — refresh them by re-copying after a re-run.

Still worth capturing fresh on the exact presenting machine/browser:

- [ ] Search results in dark theme: <http://127.0.0.1:3000> searched for `diabetes`, result list visible.
- [ ] Ranking explanation open on a result from that same search.
- [ ] Trial sheet: parsed inclusion/exclusion criteria beside the source text for a rehearsed trial (for example `NCT04164030`).
- [ ] Match results with the sample profile: satisfied, violated and unknown groups visible, de-identified profile only.
- [ ] `/info` page captured **after** warm searches and the match (a fresh server has near-empty stats).
- [ ] About page plain-language framing at <http://127.0.0.1:3000/about>.

Regenerate audit captures with the local stack running (`make local`), using
the usage headers of the scripts themselves (Node 22+ and Chrome/Chromium
required; see [runbooks/local-testing.md](runbooks/local-testing.md)):

```sh
node scripts/browser_qa.mjs --base http://127.0.0.1:3000
node scripts/ui_audit.mjs --base http://127.0.0.1:3000
node scripts/ui_audit.mjs --dist web/dist --only trial-sheet --widths 390,1280 --themes dark
node scripts/browser_qa.mjs --dist web/dist --api http://127.0.0.1:8080
```

When using `--dist`, pass `--api http://127.0.0.1:8080`: the audit scripts
default their API proxy to production, which is offline (see
[runbooks/local-testing.md](runbooks/local-testing.md)).

## Dead-link warning

`trialscope.noblechicken.me` is **offline** — hosting is paused since
2026-12-28 (README headline table: "Hosting paused 2026-12-28 (cloud credits
expired); cost of the next deployment target TBD"; the AWS stack was removed).
**Never share it, never put it in slides as a clickable demo link, and never
fall back to it mid-meeting.** The canonical and OG URLs baked into the build
still name that origin by design, ready for a relaunch
([runbooks/local-testing.md](runbooks/local-testing.md)) — that is expected,
and it is exactly why the demo runs on `127.0.0.1:3000` / `127.0.0.1:8080`.
If anyone clicks through to the dead origin during the meeting, return to the
localhost tab and continue; an explained dead link costs less confidence than
a mysterious one.

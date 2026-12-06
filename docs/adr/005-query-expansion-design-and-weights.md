# ADR 005: Query expansion design and weights

- Status: Accepted (CP10) - implemented and measured; off by default in the server
- Related: PRD v1.1 sections 7.2 and 7.5 (stage 2), `docs/logs/CP10.md`,
  `crates/engine/src/concepts.rs`, `crates/server/src/search.rs`, ADR 004

## Context

PRD 7.2 asks that a query for "heart attack" also retrieve "myocardial infarction",
using MeSH entry terms and the tree hierarchy with lower weights for broader terms,
with expansion visible in the explanation panel. The concept dictionary (ADR 004) is
available, and the question is what expansion does to retrieval quality, what it costs
in memory, and whether it should be on by default.

## Decision

- **Matching**: the query is matched as one token stream by a std-only Aho-Corasick
  automaton over the biomedical tokenizer output. Overlaps resolve left to right,
  longest match wins; equal-longest matches at the same start are all kept.
- **Expansion**: for every matched concept, add its canonical name and its other entry
  terms.
- **Weights**: terms already in the query keep `1.0`; expanded terms get `0.5`
  duplicates keep the higher weight; the output is sorted by term.
- **Caps**: 8 terms per concept, 32 terms per query.
- **In the server**, an expanded term is an *optional* scoring term, never required,
  so expansion can only add recall; each explanation entry carries its `weight` next
  to `idf`, `tf` and `contribution`.
- **Default off** (`--expand on|off`, `BROWS_PRIV_EXPAND=1`): the ablation is mixed.

## Measured ablation

`beir_eval` BM25 at k1=1.2 b=0.75 with Porter analysis, hits=1000, MeSH expansion only
(BEIR is biomedical text, not drug names):

| Collection | Expansion | nDCG@10 | MRR@10 | recall@100 |
|---|---|---:|---:|---:|
| NFCorpus | off | 0.3085 | 0.5119 | 0.2351 |
| NFCorpus | on | **0.3175** | 0.5075 | **0.2480** |
| SciFact | off | **0.6741** | **0.6386** | **0.8992** |
| SciFact | on | 0.6529 | 0.6138 | 0.8949 |

MeSH expansion helps NFCorpus (+0.009 nDCG, +0.013 recall@100) and hurts SciFact
(-0.021 nDCG, -0.005 recall@100): short vague nutrition queries benefit, precise claims
are diluted. Both directions are reported rather than tuning the default to one.

Memory on the trial index: 185 MB RSS with expansion off, 349 MB with both dictionaries
loaded (peak 391 MB), still under the 700 MB server target.

## Alternatives

- **Always on**: rejected by the SciFact result; a precise query gets worse.
- **Expand at weight 1.0**: an expansion would compete with the user's own terms;
  rejected in favor of the 0.5 discount.
- **MeSH tree ancestor expansion with per-depth weights** (PRD's full idea): not
  implemented; the v1 dictionary keeps descriptor names and entry terms only, no tree
  hierarchy. Follow-up.
- **Offline query rewriting only** (the BEIR ablation path): implemented in
  `python/nlp/expand_queries.py`, but the server needs runtime expansion to show
  weights in explanations, so both exist.

## Consequences

- Expansion is a measured, available feature, not a default - the honest state until
  clinical-trial judgments say otherwise.
- The 0.5 weight and the 8/32 caps are designed defaults, not tuned on clinical
  judgments; they are config-level constants, easy to re-measure.
- BEIR is a proxy: it measures IR metrics with binary relevance, not clinical concept
  correctness. The PRD's 300 hand-labeled snippets are still open.
- Abbreviation handling with ambiguity flags (MI, CHF, NSCLC, T2DM) is not implemented;
  MeSH entry terms cover many abbreviations without disambiguation.
- The dictionary loads lazily on the first expanded query (~3 s on the trial index);
  warming it at startup would remove that first-query cost.

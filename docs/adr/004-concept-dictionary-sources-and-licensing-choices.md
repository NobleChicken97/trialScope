# ADR 004: Concept dictionary sources and licensing choices

- Status: Accepted (CP10)
- Related: PRD v1.1 sections 4.5 and 7.2, decision D8, `docs/logs/CP10.md`,
  `ATTRIBUTION`, `python/nlp/ontology.py`, `scripts/fetch_ontology.sh`

## Context

The concept matcher needs a vocabulary of conditions and drugs that maps surface
forms to canonical concepts. The realistic sources are MeSH, RxNorm and ICD-10;
UMLS and SNOMED CT are the broad alternatives but carry license agreements with
redistribution restrictions (PRD 4.5), and PRD decision D8 restricts the project to
MeSH, RxNorm and ICD only. The 1.5GB "models, ontologies, fixtures" ledger line is the
storage budget, and the project is meant to be publishable, so every source's terms
must be knowable and every redistributed artifact must be allowed.

## Decision

- **MeSH**: stream the NLM descriptor XML straight out of `desc2026.zip` with
  `iterparse`; keep the descriptor UI, the preferred name and entry terms. Append
  **ICD-10 chapter/block names** from a static table in `python/nlp/ontology.py`: the
  22 WHO chapters plus 52 curated blocks for the chapters that dominate trial text
  (not all ~260 blocks).
- **RxNorm**: resolve the top 2,000 corpus intervention names against the public
  RxNav `approximateTerm` API (4 workers, shared throttle, 3 attempts with backoff, a
  similarity filter that drops implausible mappings). No RxNorm release file is
  downloaded. If every request failed, the build would fall back to the MeSH terms
  carried by the corpus and say so.
- **Output is a derived, compressed term table**, not a copy of the ontologies:
  `mesh_terms.tsv.zst` (31,184 concepts, 267,086 surface forms, 1,411,135 B) and
  `rxnorm_terms.tsv.zst` (1,178 concepts, 1,452 surface forms, 17,299 B), 1,428,434 B
  total - under the 20MB target. The tables live in gitignored `data/ontologies/` and
  are not redistributed; source archives are deleted after the build.
- **Licensing is recorded, not assumed**: `ATTRIBUTION` names MeSH/RxNorm as NLM
  sources, ICD-10 as WHO/CDC with its own terms, and states that NLM terms must be
  checked before redistribution. UMLS and SNOMED CT stay out.

## Alternatives

- **UMLS**: the richest concept space, but it needs a license agreement with
  restrictions and the content cannot be redistributed; rejected by D8 and PRD 4.5.
- **SNOMED CT**: same licensing problem, plus an affiliate license; rejected.
- **Full RxNorm release**: larger and under NLM terms; the RxNav lookup gets the
  needed drug names without shipping the release. Rejected for size and licensing.
- **Hand-curated lexicon**: cannot scale to trial text and would bake in the author's
  vocabulary; kept only as the parser's tiny built-in list, not the concept dictionary.
- **All ~260 ICD-10 blocks**: the static table is only as correct as the text written
  into it; the curated subset covers the dominant chapters and is documented as such.

## Consequences

- A dictionary build needs network access (NLM zip, RxNav) and is not committed, so a
  fresh checkout must run `scripts/fetch_ontology.sh` before expansion can be used.
- License review of the NLM/WHO terms is still owed before any public redistribution;
  the derived tables remain gitignored meanwhile.
- RxNorm coverage is limited to the 2,000 most frequent intervention names (1,256
  resolved, 744 rejected or failed); a rare drug may have no concept.
- ICD-10 quality is exactly the curated table's quality - the log says so openly.
- MeSH expansion averages 8.56 surface forms per concept, which is what makes
  entry-term expansion possible at all (ADR 005).

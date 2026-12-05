# ADR 001: Language and component boundaries

- Status: Accepted (CP1)
- Related: PRD v1.1 sections 10 and 22, PLAN.md section 7 (decision register)

## Context

browsPriv is a from-scratch search and eligibility engine over ClinicalTrials.gov, built by one developer on a 16GB laptop. The work spans four very different jobs:

- A retrieval core (index build, query evaluation, scoring) where latency, memory and on-disk layout are the product. The engine library must be deterministic and must do no network I/O.
- Offline data work: ingestion of the registry bulk download, biomedical text processing, eligibility-criteria parsing and ranker training, where the Python ecosystem (LightGBM, scikit-learn, spaCy-style tooling) is strongest.
- A query server with strict latency and memory budgets (p95 under 40ms search, under 300ms match; server under 700MB resident at Tier 1).
- A browser frontend that must be static-buildable and accessible.

Development happens inside WSL2 Ubuntu, while the deployment target is Linux (a small free-tier instance or Lambda). Native Windows is useful for editing and for a portability check of the Rust build (MSVC toolchain).

## Decision

- **Rust** for the engine, indexer, server and eligibility matcher. The engine library is deterministic and performs no network I/O; the server (axum) is the only network boundary.
- **Python** for ingest, nlp, the eligibility parser (which runs offline at build time) and ranker training. Python is not in the serving path. The parser is ported to Rust only if profiling shows it matters.
- **React + TypeScript** for the frontend, built as static assets.
- **WSL2 Ubuntu** for development, with the repository on the Linux filesystem (not under /mnt/c); **Linux** is the deployment target.

Component boundaries are versioned artifacts, not FFI: Python stages write checksummed files and manifests (document store, parsed eligibility rules column, exported ranker trees), and the Rust serving path reads them.

## Alternatives

- **All Python.** Fastest to prototype, but it cannot meet the memory and latency targets comfortably, and the point of the project is the systems work itself. Python stays where it is offline.
- **All Rust.** Great for serving, but slow for labeling, evaluation and ML experimentation, and LightGBM/scikit-learn live in Python.
- **Go or C++ for the engine.** Both are viable for performance. Rust was chosen for memory safety without a garbage collector, a strong ecosystem (axum, serde, criterion), and a toolchain already installed.
- **Native Windows development.** Rejected as the primary environment: deployment and CI are Linux, fuzzing and profiling tools are Linux-first, Pyserini needs Java, and cross-filesystem access under /mnt/c is slow and breaks file watching. Native Windows remains a portability check.
- **Server-side rendering or a heavy frontend framework.** Rejected: the product is a static search UI over an API; a static React build keeps the deployment free-tier friendly.

## Consequences

- Two toolchains and one shared 16GB storage budget: one shared CARGO_TARGET_DIR, one Python environment, and the disk report watches both.
- Interop is through files and manifests, so each side can be tested independently; schemas are duplicated across languages and covered by schema and parity tests.
- The reranker must be exported as text trees and evaluated in Rust, with feature and prediction parity tests against Python.
- Python code is offline-only by design; review and CI must keep it out of the serving path.
- WSL2 development means the native Windows build is a portability test only: memory-mapped file semantics differ on Windows, so the atomic index swap is tested on Linux.
- The single developer carries both stacks, which is accepted because each language is confined to the job it is best at.

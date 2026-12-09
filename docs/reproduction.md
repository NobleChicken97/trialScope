# Reproduction guide

How to rebuild the index and rerun the benchmarks. Commands are the ones
recorded in docs/logs/ and docs/runbooks/; results are in docs/benchmarks/.
Everything runs on the 9,000-study sample by default. The full registry (615,197
studies) also fits locally now that the storage cap is 40GB; see
docs/ROADMAP.md wave 0 for its status.

## Prerequisites

- WSL2 Ubuntu, repository in the Linux filesystem (not /mnt/c).
- Rust 1.100.1 (pinned by rust-toolchain.toml; rustfmt and clippy).
- Python 3.12 with a virtualenv at .venv (runs used Python 3.12.3 and
  zstandard 0.26.0; pytest and ruff are also installed).
- Java 21 for the Lucene baseline (runs used Java 21.0.13.1).
- Node 18 + npm for the web frontend (runs used Node v18.19.1, npm 9.2.0).
- Disk: the 16GB ledger is a hard cap (PRD 4.2); check it with
  `bash scripts/disk_check.sh`.

Provision the virtualenv with:

    python3 -m venv .venv
    .venv/bin/pip install --upgrade pip
    .venv/bin/pip install pytest ruff zstandard
    .venv/bin/pip install -r python/ranker/requirements.txt   # only for the reranker

The reranker additionally needs python/ranker/requirements.txt (lightgbm 4.7.0, numpy 2.5.5).

## 1. Fetch the registry sample

    python3 scripts/fetch_registry_sample.py --limit 10000 --out data/raw/sample-10000.jsonl

The pinned file has 9,000 studies (158,641,667 bytes, sha256 `79773b55...c2173`).
The full bulk snapshot (`scripts/fetch_registry.sh`) needs more space than the
ledger allows today.

## 2. Ingest into the document store

    PYTHONPATH=python .venv/bin/python -m ingest.cli \
      --input data/raw/sample-10000.jsonl \
      --out data/parsed/v1 \
      --snapshot 2026-12-06

## 3. Parse eligibility rules

    PYTHONPATH=python .venv/bin/python -m eligibility_parser.cli \
      --input data/parsed/v1 --out data/eligibility/v1

## 4. Build the index

    cargo run --release -p browspriv-indexer --bin build_index -- \
      --store data/parsed/v1 --out data/indexes/v2

`--memory-postings N` changes the segment flush budget; `--no-positions`
builds the A/B index without positions (17.4 MB instead of 21.2 MB).

## 5. Run the server

    cargo run --release -p browspriv-server -- \
      --index data/indexes/v2 --store data/parsed/v1 \
      --rules data/eligibility/v1 --addr 127.0.0.1:8080

Then, for example:
`curl -s 'http://127.0.0.1:8080/api/v1/search?q=breast%20cancer&k=3'`

## 6. BEIR judged collections

    bash scripts/fetch_beir.sh

Downloads nfcorpus, scifact and trec-covid into data/judged/beir/. At CP1 the
trec-covid mirror failed with a transient SSL error; nfcorpus and scifact are
the collections evaluated so far.

## 7. Lucene baseline

    curl -fSL -o data/lucene/anserini-fatjar.jar \
      https://repo1.maven.org/maven2/io/anserini/anserini/2.4.0/anserini-2.4.0-fatjar.jar
    sha256sum data/lucene/anserini-fatjar.jar   # expect f08cb2f...3d7d90
    bash scripts/bench_lucene.sh nfcorpus scifact

The script converts BEIR to Anserini JSONL, indexes with the fat jar, runs BM25
(k1=0.9, b=0.4) and prints nDCG@10 through scripts/eval_ndcg.py.

## 8. Our BM25 run and evaluation

    cargo build --release -p browspriv-tools
    ./target/release/beir_eval \
      --corpus data/judged/beir/nfcorpus/corpus.jsonl \
      --queries data/judged/beir/nfcorpus/queries.jsonl \
      --out target/bench/runs/nfcorpus-porter-k0.9-b0.4.run \
      --k1 0.9 --b 0.4 --hits 1000 --analysis porter
    PYTHONPATH=python .venv/bin/python -m eval.cli \
      --run target/bench/runs/nfcorpus-porter-k0.9-b0.4.run \
      --qrels data/judged/beir/nfcorpus/qrels/test.tsv \
      --metrics ndcg@10,mrr@10,recall@100

Repeat with scifact paths. The reranker follows the CP19 log:
`ranker.features` -> `ranker.train` -> `ranker.parity` -> `rerank_eval` ->
`eval.cli`.

## 9. Tests

    cargo test
    PYTHONPATH=python .venv/bin/python -m pytest python/tests
    cd web && npm install && npm test && cd ..
    make ci    # fmt, lint, test and the disk check

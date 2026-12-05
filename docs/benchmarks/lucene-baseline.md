# Lucene BM25 baselines on BEIR

Recorded: 2026-12-06. Measured in WSL2 Ubuntu, Java 21.0.13.1, Python 3.12.3.
Reproduce with `bash scripts/bench_lucene.sh` (see that file for the full pipeline).

These are the reference numbers the from-scratch engine is measured against
(PRD sections 2 and 12): Lucene BM25 via Anserini on the BEIR judged collections.

## Toolchain

| Item | Value |
| --- | --- |
| Anserini | **2.4.0** (latest version published on Maven Central at record time) |
| Jar | `data/lucene/anserini-fatjar.jar` |
| Jar URL | https://repo1.maven.org/maven2/io/anserini/anserini/2.4.0/anserini-2.4.0-fatjar.jar |
| Jar size | 117,264,821 bytes (~112 MiB) |
| SHA-256 | `f08cb2f36401899e59288620328a5f258b990bf9488ed11134ab4434633d7d90` (matches the published `.sha256`) |
| BM25 params | **k1 = 0.9, b = 0.4** (Anserini defaults, read from `SearchCollection -options`) |

The GitHub releases API returned HTTP 403 from both the Windows host and WSL, so the
version was resolved from the Maven Central listing (`io/anserini/anserini/`) instead.
The Maven fatjar is a library jar with no `Main-Class` manifest entry, so classes are
launched explicitly with `java -cp` (this is what Anserini's own `bin/run.sh` does):

```bash
JAR=data/lucene/anserini-fatjar.jar
java -cp "$JAR" io.anserini.index.IndexCollection  ...
java -cp "$JAR" io.anserini.search.SearchCollection ...
```

## Collections

The BEIR zips live in `data/judged/beir/`. Only `nfcorpus.zip` and `scifact.zip` are
present; **trec-covid is skipped** (zip missing).

| Collection | Docs | Queries evaluated (test qrels) | Judgments |
| --- | --- | --- | --- |
| nfcorpus | 3,633 | 323 | 12,334 |
| scifact | 5,183 | 300 | 339 |

Conversion (`scripts/bench_lucene.sh`):

- docs -> Anserini JsonCollection JSONL: `{"id": _id, "contents": title + ". " + text}`
- queries -> topics TSV `qid<TAB>text`, restricted to qids present in `qrels/test.tsv`
- qrels -> TREC format `qid 0 docid grade`, from `qrels/test.tsv`

## Commands

```bash
# index (per collection)
java -cp "$JAR" io.anserini.index.IndexCollection \
  -collection JsonCollection \
  -input data/lucene/converted/<name>/docs \
  -index data/lucene/<name>-index \
  -threads 2 \
  -storeRaw

# search, BM25 defaults k1=0.9 b=0.4 (per collection)
java -cp "$JAR" io.anserini.search.SearchCollection \
  -index data/lucene/<name>-index \
  -topics data/lucene/converted/<name>/topics.tsv \
  -topicReader <TsvString | TsvInt> \
  -output data/lucene/runs/<name>-bm25.run.tsv \
  -bm25 \
  -hits 1000

# evaluate
python3 scripts/eval_ndcg.py data/lucene/runs/<name>-bm25.run.tsv \
  data/lucene/converted/<name>/qrels.trec
```

## Results (nDCG@10)

| Collection | nDCG@10 | Index size | Run lines |
| --- | --- | --- | --- |
| nfcorpus | **0.3218** | 4.3 MB | 130,782 |
| scifact | **0.6789** | 5.9 MB | 294,041 |

`scripts/eval_ndcg.py` uses gain = raw relevance grade, discount = log2(rank + 1),
rank starting at 1, truncated at 10. Queries that are in the qrels but have no run
line count as 0, matching the BEIR convention.

## Deviations and caveats

- **Pyserini deviation (deliberate):** the brief for this work named Pyserini, but the
  storage ledger is nearly full and installing it pulls torch/transformers (multi-GB).
  The Anserini fat jar was used directly instead: it *is* Lucene + BM25, so the
  baseline is the same retrieval model without the Python wrapper. The only thing
  lost is Pyserini's `-bm25` CLI sugar; k1/b defaults are identical (0.9 / 0.4).
- `java -jar` does not work with the Maven fatjar (no `Main-Class`); `java -cp` with
  the explicit main classes is used instead.
- Topic reader: `TsvInt` requires integer qids, but nfcorpus uses string qids such as
  `PLAIN-2`, so nfcorpus uses `TsvString`; scifact keeps `TsvInt`.
- 15 of the 323 nfcorpus test queries return no hits (e.g. `amnesia`, `okra`,
  `Zoloft`): they are single terms absent from the corpus. They score 0 and lower
  the mean, as they would for any BM25 run on this collection.
- Only the BEIR test split is evaluated (`qrels/test.tsv`); train/dev judgments are
  ignored.
- Anserini's JsonCollection expects a directory of `*.jsonl` files, not a single
  file path, hence `converted/<name>/docs/docs.jsonl`.

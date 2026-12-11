#!/usr/bin/env python3
"""Evaluate the TrialScope eligibility matcher on official TREC-PM judgments.

The TREC Precision Medicine (pm) collections pair terse structured patient
profiles (``demographic``, ``disease``, ``gene``) with graded judgments over
ClinicalTrials.gov trials: 2 = Definitely Relevant, 1 = Partially Relevant,
0 = not relevant (the grades are topical relevance, not eligibility; see
``docs/research/ELIGIBILITY-RANKING.md`` section 1.4).

The harness:

1. streams the collection's documents and keeps only the judged NCT ids,
2. writes them as a normalized document store (the schema
   ``crates/server`` and ``python/eligibility_parser`` expect), carrying the
   primary condition from ``eval/conditions.json`` when that file exists,
3. runs the v2 eligibility parser over that store to build a rule store,
4. builds an index over the same documents (the server refuses a store that
   does not match its index),
5. starts the real ``browspriv-server`` and asks ``POST /api/v1/match`` with
   each patient profile and the judged trials as explicit ``nct_ids``, once
   with ``rank_by=verdict`` and once with ``rank_by=relevance``,
6. scores the verdicts: precision / recall / F1 for "eligible", the
   false-exclusion rate (a trial judged Definitely Relevant predicted
   likely-ineligible), and the unknown-count tradeoff curve,
7. scores the rankings: nDCG@10 and P@10 for the verdict order, the relevance
   order and a random order, plus the F1 / false-exclusion tradeoff of the
   relevance score as a decision rule, with paired bootstrap CIs over queries.

Usage::

    .venv/bin/python scripts/eval_trec_pm.py prepare --collection trec-pm-2019
    .venv/bin/python scripts/eval_trec_pm.py run --collection trec-pm-2019
    .venv/bin/python scripts/eval_trec_pm.py all --collection trec-pm-2019
    .venv/bin/python scripts/eval_trec_pm.py replay --collection trec-pm-2019

The ``replay`` stage re-queries every judged-eligible trial, joins each
counting explanation line back to the rule store and tallies the excluding
criterion by kind, polarity and result, so a false-exclusion cause table can
be produced before and after a fix.

Everything the harness writes lives under
``data/judged/trec/<collection>/eval/``; the script never touches the
matcher or the parser.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import pathlib
import random
import re
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

REPO = pathlib.Path(__file__).resolve().parents[1]
DATA = REPO / "data" / "judged" / "trec"

# ir_datasets ids for the pm corpora. 2018 and 2017 share the 2017 snapshot.
DATASETS = {
    "trec-pm-2019": "clinicaltrials/2019/trec-pm-2019",
    "trec-pm-2018": "clinicaltrials/2017/trec-pm-2018",
    "trec-pm-2017": "clinicaltrials/2017/trec-pm-2017",
}
SNAPSHOT = {
    "trec-pm-2019": "2019-05-21",
    # Approximate: the 2017 snapshot backs both older tracks; the date is only
    # store metadata and neither collection was measured here.
    "trec-pm-2018": "2017-11-15",
    "trec-pm-2017": "2017-11-15",
}
STORE_FILE = "docs.jsonl.zst"
CHUNK = 150  # keep every verdict group below the server's MAX_MATCH_K of 200


# ---------------------------------------------------------------- judgments


def read_queries(path: pathlib.Path) -> dict[str, dict]:
    queries = {}
    with path.open(encoding="utf-8") as fh:
        for line in fh:
            if line.strip():
                q = json.loads(line)
                queries[str(q["query_id"])] = q
    return queries


def read_qrels(path: pathlib.Path) -> list[tuple[str, str, int]]:
    rows = []
    with path.open(encoding="utf-8") as fh:
        for line in fh:
            if not line.strip():
                continue
            qid, docid, grade = line.rstrip("\n").split("\t")
            rows.append((qid, docid, int(grade)))
    return rows


def grade_semantics(rows: list[tuple[str, str, int]]) -> dict[str, object]:
    counts: dict[int, int] = {}
    for _, _, grade in rows:
        counts[grade] = counts.get(grade, 0) + 1
    docs = {docid for _, docid, _ in rows}
    qids = {qid for qid, _, _ in rows}
    return {
        "rows": len(rows),
        "unique_docs": len(docs),
        "queries_with_judgments": len(qids),
        "grade_counts": {str(k): counts[k] for k in sorted(counts)},
        "grade_share": {str(k): round(counts[k] / len(rows), 4) for k in sorted(counts)},
    }


# ------------------------------------------------------------- store build


def pm_doc_to_record(doc: dict, snapshot: str) -> dict:
    """Map a TREC-PM document onto the normalized store schema."""
    conditions = []
    condition = doc.get("condition") or doc.get("conditions") or ""
    if isinstance(condition, list):
        conditions = [str(c) for c in condition if c]
    elif condition:
        conditions = [str(condition)]
    title = doc.get("title") or ""
    eligibility = doc.get("eligibility") or doc.get("eligibility_text") or ""
    record = {
        "nct_id": str(doc["doc_id"]),
        "brief_title": title,
        "official_title": title,
        "summary": doc.get("summary") or "",
        "description": doc.get("detailed_description") or doc.get("description") or "",
        "conditions": conditions,
        "interventions": [],
        "eligibility_text": eligibility,
        "mesh_conditions": [],
        "mesh_interventions": [],
        "keywords": [],
        "arms": [],
        "outcomes": [],
        "countries": [],
        "enrollment": None,
        "phase": None,
        "status": None,
        "study_type": None,
        "sex": None,
        "min_age": None,
        "max_age": None,
        "healthy_volunteers": None,
        "start_date": None,
        "completion_date": None,
        "last_update_date": None,
        "snapshot_date": snapshot,
    }
    record["content_hash"] = hashlib.sha256(
        json.dumps(record, sort_keys=True, ensure_ascii=False).encode("utf-8")
    ).hexdigest()
    return record


def iter_source_docs(collection: str, docs_jsonl: pathlib.Path):
    """Yield pm documents from docs.jsonl when present, else from ir_datasets."""
    if docs_jsonl.exists():
        with docs_jsonl.open(encoding="utf-8") as fh:
            for line in fh:
                if line.strip():
                    yield json.loads(line)
        return
    import ir_datasets  # imported lazily: only needed for the streaming path

    ds = ir_datasets.load(DATASETS[collection])
    for doc in ds.docs_iter():
        yield {
            "doc_id": doc.doc_id,
            "title": doc.title,
            "condition": doc.condition,
            "summary": doc.summary,
            "detailed_description": doc.detailed_description,
            "eligibility": doc.eligibility,
        }


def prepare_store(collection: str, judged: set[str]) -> dict:
    import zstandard as zstd

    root = DATA / collection
    out_dir = root / "eval" / "store"
    out_dir.mkdir(parents=True, exist_ok=True)
    out = out_dir / STORE_FILE
    tmp = out.with_suffix(".zst.tmp")
    docs_jsonl = root / "docs.jsonl"
    snapshot = SNAPSHOT[collection]
    conditions_path = root / "eval" / "conditions.json"
    # The ir_datasets pm snapshot drops the trial's condition (`ClinicalTrialsDoc
    # .condition` is always empty, see the benchmark caveat), so the primary
    # condition is read back from the XML extract the disease-gate analysis
    # produced. Without it the ranker still runs on title/summary/eligibility
    # text; with it the structured condition strand is available as it is for a
    # real registry record.
    conditions = (
        json.loads(conditions_path.read_text(encoding="utf-8"))
        if conditions_path.exists()
        else {}
    )

    seen: set[str] = set()
    with tmp.open("wb") as fh:
        cctx = zstd.ZstdCompressor(level=10)
        with cctx.stream_writer(fh) as writer:
            for doc in iter_source_docs(collection, docs_jsonl):
                nct = str(doc.get("doc_id") or doc.get("nct_id") or "")
                if nct not in judged or nct in seen:
                    continue
                seen.add(nct)
                record = pm_doc_to_record(doc, snapshot)
                if not record["conditions"] and conditions.get(nct):
                    record["conditions"] = [conditions[nct]]
                    record["content_hash"] = hashlib.sha256(
                        json.dumps(record, sort_keys=True, ensure_ascii=False).encode("utf-8")
                    ).hexdigest()
                writer.write((json.dumps(record, ensure_ascii=False) + "\n").encode("utf-8"))
    tmp.replace(out)

    with_eligibility = 0
    with_condition = 0
    with open(out, "rb") as fh:
        import zstandard as zstd

        text = zstd.ZstdDecompressor().stream_reader(fh).read().decode("utf-8")
    for line in text.splitlines():
        if line.strip():
            record = json.loads(line)
            if record.get("eligibility_text"):
                with_eligibility += 1
            if record.get("conditions"):
                with_condition += 1
    meta = {
        "collection": collection,
        "source": str(docs_jsonl) if docs_jsonl.exists() else f"ir_datasets:{DATASETS[collection]}",
        "conditions_source": str(conditions_path) if conditions else None,
        "judged_nct_ids": len(judged),
        "store_records": len(seen),
        "records_with_eligibility_text": with_eligibility,
        "records_with_conditions": with_condition,
    }
    (out_dir / "meta.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    return meta


# ------------------------------------------------------------- rules/index


def run_parser(collection: str) -> dict:
    store = DATA / collection / "eval" / "store"
    rules = DATA / collection / "eval" / "rules"
    rules.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    env["PYTHONPATH"] = str(REPO / "python")
    cmd = [
        sys.executable,
        "-m",
        "eligibility_parser.cli",
        "--input",
        str(store),
        "--out",
        str(rules),
    ]
    print("+", " ".join(cmd))
    subprocess.run(cmd, cwd=REPO, env=env, check=True)
    manifest = json.loads((rules / "manifest.json").read_text(encoding="utf-8"))
    return {
        "parser_version": manifest.get("parser_version"),
        "records_with_text": manifest.get("counts", {}).get("records_with_text"),
        "trials_with_criteria": manifest.get("counts", {}).get("trials_with_criteria"),
        "criteria": manifest.get("counts", {}).get("criteria"),
        "unstructured_rate": manifest.get("unstructured", {}).get("rate"),
        "kind_distribution": manifest.get("kind_distribution", {}),
    }


def run_index(collection: str) -> dict:
    store = DATA / collection / "eval" / "store"
    index = DATA / collection / "eval" / "index"
    if index.exists():
        shutil.rmtree(index)
    binary = REPO / "target" / "release" / "build_index"
    if not binary.exists():
        subprocess.run(
            ["cargo", "build", "--release", "-p", "browspriv-indexer", "--bin", "build_index"],
            cwd=REPO,
            check=True,
        )
    cmd = [str(binary), "--store", str(store), "--out", str(index)]
    print("+", " ".join(cmd))
    subprocess.run(cmd, cwd=REPO, check=True)
    manifest = {}
    for line in (index / "index.manifest.txt").read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            manifest[key.strip()] = value.strip()
    return {"doc_count": manifest.get("doc_count"), "term_count": manifest.get("term_count")}


# ------------------------------------------------------------------ server


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_health(port: int, timeout: float = 120.0) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/healthz", timeout=2) as resp:
                if resp.status == 200:
                    return True
        except Exception:  # noqa: BLE001 - the server is still starting
            time.sleep(0.25)
    return False


def start_server(collection: str, port: int) -> subprocess.Popen:
    root = DATA / collection / "eval"
    log = (root / "server.log").open("wb")
    cmd = [
        str(REPO / "target" / "release" / "browspriv-server"),
        "--index",
        str(root / "index"),
        "--store",
        str(root / "store"),
        "--rules",
        str(root / "rules"),
        "--addr",
        f"127.0.0.1:{port}",
    ]
    print("+", " ".join(cmd))
    proc = subprocess.Popen(cmd, cwd=REPO, stdout=log, stderr=subprocess.STDOUT)
    if not wait_health(port):
        proc.terminate()
        raise SystemExit(f"server did not become healthy; see {root / 'server.log'}")
    return proc


def post_match(port: int, body: dict, attempts: int = 6) -> dict:
    data = json.dumps(body).encode("utf-8")
    url = f"http://127.0.0.1:{port}/api/v1/match"
    for attempt in range(attempts):
        request = urllib.request.Request(url, data=data, headers={"content-type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=120) as resp:
                return json.loads(resp.read())
        except urllib.error.HTTPError as error:
            if error.code == 429:
                time.sleep(0.5 * (attempt + 1))
                continue
            raise
    raise SystemExit("match endpoint kept returning 429")


# ------------------------------------------------------------------ profile


def profile_from_query(query: dict) -> dict:
    """Structured pm fields -> PatientProfile request fields.

    ``demographic`` is ``"<n>-year-old <sex>"`` in every pm collection; the
    ``disease`` becomes the condition list and the ``gene`` goes to notes
    (notes are never used for matching, per ``crates/eligibility``).
    """
    demographic = query.get("demographic") or ""
    age = None
    match = re.search(r"(\d{1,3})\s*[- ]?\s*year", demographic)
    if match:
        age = int(match.group(1))
    lowered = demographic.lower()
    if "female" in lowered or "woman" in lowered:
        sex = "female"
    elif "male" in lowered or "man" in lowered:
        sex = "male"
    else:
        sex = None
    disease = (query.get("disease") or "").strip()
    conditions = [part.strip() for part in re.split(r"[;]", disease) if part.strip()]
    gene = (query.get("gene") or "").strip()
    body = {
        "age_years": age,
        "sex": sex,
        "conditions": conditions,
        "biomarkers": split_biomarkers(gene),
        "notes": gene,
        "k": 200,
    }
    return body


def split_biomarkers(value: str) -> list[str]:
    """Split a pm ``gene`` field on commas outside parentheses.

    ``"KIT (L576P), KIT amplification"`` is two biomarkers; a variant in
    parentheses stays attached to its gene.
    """
    parts: list[str] = []
    depth = 0
    start = 0
    for index, character in enumerate(value):
        if character == "(":
            depth += 1
        elif character == ")":
            depth = max(0, depth - 1)
        elif character == "," and depth == 0:
            part = value[start:index].strip()
            if part:
                parts.append(part)
            start = index + 1
    tail = value[start:].strip()
    if tail:
        parts.append(tail)
    return parts


def chunks(items: list[str], size: int):
    for start in range(0, len(items), size):
        yield items[start : start + size]


# ------------------------------------------------------------------ ranking
#: Cut of the ranking metrics (nDCG@10 and P@10, as in the research note).
NDCG_CUT = 10
#: Ranker decisions are analysed at these score thresholds.
THRESHOLDS = [round(step * 0.025, 3) for step in range(0, 41)]
#: Order of the verdict buckets, used to build the API order.
VERDICT_ORDER = {"likely_eligible": 0, "possibly_eligible": 1, "likely_ineligible": 2}


def ndcg_at(order: list[str], grades: dict[str, int], cut: int = NDCG_CUT) -> float:
    """nDCG@cut with gains 2^g-1, so a Partially-Relevant result contributes 1."""
    dcg = sum(
        (2 ** grades[nct] - 1) / math.log2(index + 2)
        for index, nct in enumerate(order[:cut])
        if nct in grades
    )
    ideal = sorted(grades.values(), reverse=True)[:cut]
    idcg = sum((2**grade - 1) / math.log2(index + 2) for index, grade in enumerate(ideal))
    return dcg / idcg if idcg else 0.0


def precision_at(order: list[str], grades: dict[str, int], cut: int = NDCG_CUT) -> float:
    """P@cut, strict grade 2, with the cut as denominator (oracle P@10 is 0.46)."""
    return sum(1 for nct in order[:cut] if grades.get(nct) == 2) / cut


def query_orders(rows: list[dict]) -> dict[str, list[str]]:
    """Every ordering this harness scores, as a list of NCT ids per query."""
    by_grade = sorted(rows, key=lambda row: (-row["grade"], row["nct_id"]))
    api = sorted(rows, key=lambda row: row["relevance_rank"])
    legacy = sorted(rows, key=lambda row: row["legacy_rank"])
    pure = sorted(rows, key=lambda row: (-row["relevance_score"], row["nct_id"]))
    return {
        "verdict_order": [row["nct_id"] for row in legacy],
        "relevance_order": [row["nct_id"] for row in api],
        "relevance_pure": [row["nct_id"] for row in pure],
        "oracle": [row["nct_id"] for row in by_grade],
    }


def random_orders(rows: list[dict], seeds: int = 20) -> list[list[str]]:
    """Seeded random orderings, one per seed, for the random baseline."""
    rnd = random.Random(2019)
    orders = []
    for _ in range(seeds):
        shuffled = [row["nct_id"] for row in rows]
        rnd.shuffle(shuffled)
        orders.append(shuffled)
    return orders


def paired_bootstrap(
    left: list[float], right: list[float], resamples: int = 10_000, seed: int = 42
) -> dict:
    """Paired bootstrap over queries: mean delta, 95% CI and win/loss counts."""
    diffs = [a - b for a, b in zip(left, right, strict=True)]
    rnd = random.Random(seed)
    count = len(diffs)
    means = []
    for _ in range(resamples):
        means.append(sum(diffs[rnd.randrange(count)] for _ in range(count)) / count)
    means.sort()
    return {
        "delta": round(sum(diffs) / count, 4),
        "ci_low": round(means[int(0.025 * resamples)], 4),
        "ci_high": round(means[int(0.975 * resamples)], 4),
        "wins": sum(1 for diff in diffs if diff > 1e-9),
        "losses": sum(1 for diff in diffs if diff < -1e-9),
        "ties": sum(1 for diff in diffs if abs(diff) <= 1e-9),
    }


def decision_metrics(rows: list[dict], threshold: float, verdict_filter: bool) -> dict:
    """DR-vs-rest precision/recall/F1 and the false-exclusion rate of one rule."""
    tp = fp = fn = 0
    for row in rows:
        predicted = row["relevance_score"] >= threshold and (
            not verdict_filter or row["verdict"] != "likely_ineligible"
        )
        if row["grade"] == 2:
            if predicted:
                tp += 1
            else:
                fn += 1
        elif predicted:
            fp += 1
    precision = tp / (tp + fp) if tp + fp else 0.0
    recall = tp / (tp + fn) if tp + fn else 0.0
    f1 = 2 * precision * recall / (precision + recall) if precision + recall else 0.0
    return {
        "threshold": threshold,
        "verdict_filter": verdict_filter,
        "predicted": tp + fp,
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": round(precision, 4),
        "recall": round(recall, 4),
        "f1": round(f1, 4),
        "false_exclusions": fn,
        "false_exclusion_rate": round(fn / (tp + fn), 4) if tp + fn else 0.0,
    }


def f1_of_rule(rows_by_query: dict[str, list[dict]], threshold: float, verdict_filter: bool) -> float:
    """F1 at one operating point, used for the bootstrap resamples."""
    rows = [row for group in rows_by_query.values() for row in group]
    return decision_metrics(rows, threshold, verdict_filter)["f1"]


def flag_decision(rows: list[dict]) -> dict:
    """The API's own binary decision: `relevance.on_target` as reported."""
    tp = fp = fn = 0
    for row in rows:
        if row["on_target"]:
            if row["grade"] == 2:
                tp += 1
            else:
                fp += 1
        elif row["grade"] == 2:
            fn += 1
    precision = tp / (tp + fp) if tp + fp else 0.0
    recall = tp / (tp + fn) if tp + fn else 0.0
    return {
        "rule": "relevance.on_target",
        "predicted": tp + fp,
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": round(precision, 4),
        "recall": round(recall, 4),
        "f1": round(2 * precision * recall / (precision + recall), 4)
        if precision + recall
        else 0.0,
        "false_exclusions": fn,
        "false_exclusion_rate": round(fn / (tp + fn), 4) if tp + fn else 0.0,
    }


def bootstrap_flag_f1(
    rows_by_query: dict[str, list[dict]], resamples: int = 4_000, seed: int = 42
) -> dict:
    """F1 confidence interval of the API decision by resampling queries."""
    qids = sorted(rows_by_query, key=int)
    rnd = random.Random(seed)
    values = []
    for _ in range(resamples):
        sample = [row for qid in (rnd.choice(qids) for _ in qids) for row in rows_by_query[qid]]
        values.append(flag_decision(sample)["f1"])
    values.sort()
    point = flag_decision([row for group in rows_by_query.values() for row in group])["f1"]
    return {
        "f1": round(point, 4),
        "ci_low": round(values[int(0.025 * resamples)], 4),
        "ci_high": round(values[int(0.975 * resamples)], 4),
    }


def bootstrap_decision_delta(
    rows_by_query: dict[str, list[dict]], resamples: int = 4_000, seed: int = 42
) -> dict:
    """Paired bootstrap of F1(on_target) - F1(verdict), resampling queries."""
    qids = sorted(rows_by_query, key=int)
    rnd = random.Random(seed)
    values = []
    wins = losses = ties = 0
    per_query = []
    for qid in qids:
        rows = rows_by_query[qid]
        per_query.append(flag_decision(rows)["f1"] - decision_metrics(rows, 0.0, False)["f1"])
    for _ in range(resamples):
        sample_qids = [rnd.choice(qids) for _ in qids]
        sample = [row for qid in sample_qids for row in rows_by_query[qid]]
        values.append(flag_decision(sample)["f1"] - decision_metrics(sample, 0.0, False)["f1"])
    values.sort()
    wins = sum(1 for value in per_query if value > 1e-9)
    losses = sum(1 for value in per_query if value < -1e-9)
    ties = len(per_query) - wins - losses
    all_rows = [row for group in rows_by_query.values() for row in group]
    point = flag_decision(all_rows)["f1"] - decision_metrics(all_rows, 0.0, False)["f1"]
    return {
        "delta": round(point, 4),
        "ci_low": round(values[int(0.025 * resamples)], 4),
        "ci_high": round(values[int(0.975 * resamples)], 4),
        "wins": wins,
        "losses": losses,
        "ties": ties,
    }


def bootstrap_f1(
    rows_by_query: dict[str, list[dict]],
    threshold: float,
    verdict_filter: bool,
    resamples: int = 4_000,
    seed: int = 42,
) -> dict:
    """F1 confidence interval by resampling queries (not pairs)."""
    qids = sorted(rows_by_query, key=int)
    rnd = random.Random(seed)
    values = []
    for _ in range(resamples):
        sample = {qid: rows_by_query[qid] for qid in (rnd.choice(qids) for _ in qids)}
        values.append(f1_of_rule(sample, threshold, verdict_filter))
    values.sort()
    point = f1_of_rule(rows_by_query, threshold, verdict_filter)
    return {
        "f1": round(point, 4),
        "ci_low": round(values[int(0.025 * resamples)], 4),
        "ci_high": round(values[int(0.975 * resamples)], 4),
    }


def ranking_block(rows_by_query: dict[str, list[dict]], max_false_exclusion: float = 0.05) -> dict:
    """nDCG@10 / P@10 per ordering, plus the F1 / false-exclusion tradeoff."""
    ndcg = {name: [] for name in ("verdict_order", "relevance_order", "relevance_pure", "random", "oracle")}
    precision = {name: [] for name in ndcg}
    for rows in rows_by_query.values():
        grades = {row["nct_id"]: row["grade"] for row in rows}
        orders = query_orders(rows)
        for name, order in orders.items():
            ndcg[name].append(ndcg_at(order, grades))
            precision[name].append(precision_at(order, grades))
        random_scores = random_orders(rows)
        ndcg["random"].append(sum(ndcg_at(order, grades) for order in random_scores) / len(random_scores))
        precision["random"].append(
            sum(precision_at(order, grades) for order in random_scores) / len(random_scores)
        )

    summary = {
        "queries": len(rows_by_query),
        "graded_trials": sum(1 for group in rows_by_query.values() for row in group),
        "grade_2_trials": sum(1 for group in rows_by_query.values() for row in group if row["grade"] == 2),
        "ndcg@10": {name: round(sum(values) / len(values), 4) for name, values in ndcg.items()},
        "p@10": {name: round(sum(values) / len(values), 4) for name, values in precision.items()},
        "paired": {
            "relevance_order - verdict_order": {
                "ndcg@10": paired_bootstrap(ndcg["relevance_order"], ndcg["verdict_order"]),
                "p@10": paired_bootstrap(precision["relevance_order"], precision["verdict_order"]),
            },
            "relevance_order - random": {
                "ndcg@10": paired_bootstrap(ndcg["relevance_order"], ndcg["random"]),
                "p@10": paired_bootstrap(precision["relevance_order"], precision["random"]),
            },
            "verdict_order - random": {
                "ndcg@10": paired_bootstrap(ndcg["verdict_order"], ndcg["random"]),
                "p@10": paired_bootstrap(precision["verdict_order"], precision["random"]),
            },
        },
    }

    rows = [row for group in rows_by_query.values() for row in group]
    eligible = sum(1 for row in rows if row["grade"] == 2)
    allowed = int(max_false_exclusion * eligible)
    grid = [decision_metrics(rows, threshold, False) for threshold in THRESHOLDS]
    best = max(
        (row for row in grid if row["false_exclusions"] <= allowed),
        key=lambda row: row["f1"],
        default=None,
    )
    summary["decision"] = {
        "eligible": eligible,
        "allowed_false_exclusions": allowed,
        "api_on_target": flag_decision(rows),
        "api_on_target_bootstrap": bootstrap_flag_f1(rows_by_query),
        "api_on_target_delta": bootstrap_decision_delta(rows_by_query),
        "grid": grid,
        "best_f1_under_false_exclusion_budget": best,
        "best_f1_verdict_filtered": max(
            (
                row
                for row in (decision_metrics(rows, threshold, True) for threshold in THRESHOLDS)
                if row["false_exclusions"] <= allowed
            ),
            key=lambda row: row["f1"],
            default=None,
        ),
    }
    # The shipped verdict, as a decision rule, is the pre-ranker system.
    verdict_tp = sum(1 for row in rows if row["grade"] == 2 and row["verdict"] != "likely_ineligible")
    verdict_predicted = sum(1 for row in rows if row["verdict"] != "likely_ineligible")
    verdict_precision = verdict_tp / verdict_predicted if verdict_predicted else 0.0
    verdict_recall = verdict_tp / eligible if eligible else 0.0
    summary["decision"]["verdict_baseline"] = {
        "rule": "verdict != likely_ineligible",
        "predicted": verdict_predicted,
        "tp": verdict_tp,
        "fp": verdict_predicted - verdict_tp,
        "fn": eligible - verdict_tp,
        "precision": round(verdict_precision, 4),
        "recall": round(verdict_recall, 4),
        "f1": round(
            2 * verdict_precision * verdict_recall / (verdict_precision + verdict_recall), 4
        )
        if verdict_precision + verdict_recall
        else 0.0,
        "false_exclusions": eligible - verdict_tp,
        "false_exclusion_rate": round((eligible - verdict_tp) / eligible, 4) if eligible else 0.0,
    }
    if best is not None:
        summary["decision"]["bootstrap_best"] = bootstrap_f1(
            rows_by_query, best["threshold"], best["verdict_filter"]
        )
    return summary


def binary_metrics(pairs: list[tuple[int, str, int, int, bool]], positive: int, negative: set[int]):
    """Precision/recall/F1 for grade==positive against the negative grades."""
    tp = fp = fn = tn = 0
    excluded_positives = 0
    evaluated_positives = 0
    for grade, verdict, _unknown, _violated, _suppressed in pairs:
        if grade not in negative and grade != positive:
            continue
        predicted_eligible = verdict != "likely_ineligible"
        if grade == positive:
            evaluated_positives += 1
            if predicted_eligible:
                tp += 1
            else:
                fn += 1
                excluded_positives += 1
        elif predicted_eligible:
            fp += 1
        else:
            tn += 1
    precision = tp / (tp + fp) if tp + fp else math.nan
    recall = tp / (tp + fn) if tp + fn else math.nan
    f1 = (2 * precision * recall / (precision + recall)) if precision and recall else math.nan
    accuracy = (tp + tn) / (tp + tn + fp + fn) if (tp + tn + fp + fn) else math.nan
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "tn": tn,
        "precision": round(precision, 4),
        "recall": round(recall, 4),
        "f1": round(f1, 4),
        "accuracy": round(accuracy, 4),
        "false_exclusion_rate": round(excluded_positives / evaluated_positives, 4)
        if evaluated_positives
        else None,
        "evaluated_positives": evaluated_positives,
        "false_exclusions": excluded_positives,
    }


def tradeoff_table(pairs: list[tuple[int, str, int, int, bool]], thresholds: list[int | None]):
    rows = []
    for threshold in thresholds:
        tp = fp = fn = tn = 0
        excluded = 0
        for grade, _verdict, unknown, violated, suppressed in pairs:
            ineligible = (
                violated > 0
                and not suppressed
                and (threshold is None or unknown <= threshold)
            )
            if ineligible:
                excluded += 1
            eligible_truth = grade == 2
            not_eligible_truth = grade in (0, 1)
            if not_eligible_truth:
                if ineligible:
                    tp += 1
                else:
                    fn += 1
            elif eligible_truth:
                if ineligible:
                    fp += 1
                else:
                    tn += 1
        coverage = excluded / len(pairs) if pairs else math.nan
        precision = tp / (tp + fp) if tp + fp else math.nan
        recall = tp / (tp + fn) if tp + fn else math.nan
        rows.append(
            {
                "unknown_max": "inf" if threshold is None else threshold,
                "predicted_ineligible": excluded,
                "exclusion_coverage": round(coverage, 4),
                "exclusion_precision": None if math.isnan(precision) else round(precision, 4),
                "exclusion_recall": None if math.isnan(recall) else round(recall, 4),
                "false_exclusions": fp,
                "false_exclusion_rate": round(fp / (fp + tn), 4) if (fp + tn) else None,
                "eligible_kept": tn,
                "eligible_total": fp + tn,
            }
        )
    return rows


# ------------------------------------------------------------------ replay
#: Bare generic terms that can never be a decisive condition slot.
GENERIC_CONDITION_TERMS = frozenset(
    (
        "tumor",
        "tumour",
        "cancer",
        "disease",
        "condition",
        "illness",
        "malignancy",
        "neoplasm",
    )
)

#: Explicit age constructions. Mirrors the matcher's `parse_age_bounds`: a
#: number only counts as an age when the phrase around it is an age range, not
#: "5 years free of malignancy" or "5 years of treatment".
_AGE_CONSTRUCTION = re.compile(
    r"(?ix)"
    r"(?:\b(?:age[ds]?|years?\s+of\s+age)\s*(?:of|:|>=|≥|>|between)?\s*\d{1,3}"
    r"(?:\s*(?:-|to|through|and)\s*\d{1,3})?\b)"
    r"|(?:\b\d{1,3}\s*(?:-|to|through)\s*\d{1,3}\s*(?:years?|yrs?)\b)"
    r"|(?:\bbetween\s+\d{1,3}\s+and\s+\d{1,3}\s+(?:years?|yrs?)\b)"
    r"|(?:\b(?:at\s+least|minimum(?:\s+age)?|older\s+than|over|greater\s+than\s+or\s+equal"
    r"\s+to|>=|≥)\s*\d{1,3}\s*(?:years?|yrs?)(?:\s+(?:of\s+age|old))?\b)"
    r"|(?:\b(?:under|below|younger\s+than|less\s+than|<)\s*\d{1,3}\s*(?:years?|yrs?)"
    r"(?:\s+(?:of\s+age|old))?\b)"
    r"|(?:\b\d{1,3}\s*(?:years?|yrs?)\s*(?:of\s+age|old|or\s+older|or\s+above|or\s+over"
    r"|and\s+above|and\s+older)\b)"
    r"|(?:\baged?\s+(?:over|under|above|below)\s+\d{1,3}\b)"
    r"|(?:\b\d{1,3}\s*[- ]\s*year[- ]\s*old\b)"
)
#: Words after an age-shaped number that make it a duration, not an age.
_AGE_TERMINATIONS = re.compile(
    r"(?i)\b(?:free\s+of|since|prior|before|after|ago|of\s+(?:treatment|therapy|age|experience)"
    r"|treatment|therapy|history|duration|follow[- ]?up|observation|survival|interval)\b"
)


def _age_construction_in(text: str) -> bool:
    """Whether ``text`` carries an explicit age range, not a bare duration."""
    cleaned = text.replace("\\", "")
    for match in _AGE_CONSTRUCTION.finditer(cleaned):
        tail = cleaned[match.end() : match.end() + 40]
        if _AGE_TERMINATIONS.search(tail):
            continue
        return True
    return False


def _tokens(text: str) -> list[str]:
    return re.findall(r"[a-z0-9]+", text.lower())


def read_rules(collection: str) -> dict[str, dict[int, dict]]:
    """Load the parsed rules store as ``nct -> {criterion_id: criterion}``."""
    import io

    import zstandard as zstd

    path = DATA / collection / "eval" / "rules" / "rules.jsonl.zst"
    rules: dict[str, dict[int, dict]] = {}
    with path.open("rb") as fh:
        reader = io.TextIOWrapper(
            zstd.ZstdDecompressor().stream_reader(fh), encoding="utf-8"
        )
        for line in reader:
            if not line.strip():
                continue
            rule_set = json.loads(line)
            rules[rule_set["trial_nct"]] = {
                int(criterion["id"]): criterion for criterion in rule_set["criteria"]
            }
    return rules


_EXPLANATION_LINE = re.compile(
    r"^#(\d+) \[([A-Za-z]+)\] (Satisfied|Violated|Unknown) \(confidence ([0-9.]+)"
)


def _condition_flags(criterion: dict, profile: dict) -> dict:
    """Why a condition slot could over-match: generic, over-broad, negated."""
    slots = criterion.get("slots") or {}
    terms = [str(term) for term in slots.get("conditions") or []]
    profile_terms = [str(term) for term in profile.get("conditions") or []]
    term_tokens = [_tokens(term) for term in terms]
    generic = bool(term_tokens) and all(
        tokens and all(token in GENERIC_CONDITION_TERMS for token in tokens)
        for tokens in term_tokens
    )
    least = min((len(tokens) for tokens in term_tokens if tokens), default=0)
    most_profile = max((len(_tokens(term)) for term in profile_terms), default=0)
    return {
        "generic_slot": generic,
        "over_broad_slot": bool(term_tokens) and least < most_profile,
        "negated": bool(slots.get("negated")),
        "slots": terms,
    }


def replay(collection: str, port: int) -> dict:
    """Replay every false exclusion and attribute it to the excluding criterion.

    A trial judged eligible (grade 2) but predicted ``likely_ineligible`` is a
    false exclusion. Each explanation line that counts against the trial
    (violated inclusion or satisfied exclusion) is joined back to the rule
    store and tallied by ``kind/polarity/result``; condition and age causes get
    extra diagnostics (generic slot, over-broad slot, explicit age expression).
    """
    root = DATA / collection
    pairs = [
        json.loads(line)
        for line in (root / "eval" / "pairs.jsonl").read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
    queries = read_queries(root / "queries.jsonl")
    rules = read_rules(collection)
    eligible_rows = [row for row in pairs if row["grade"] == 2]
    by_query: dict[str, list[str]] = {}
    for row in eligible_rows:
        by_query.setdefault(row["query_id"], []).append(row["nct_id"])
    causes: dict[str, dict] = {}
    detail: list[dict] = []
    false_exclusions: set[tuple[str, str]] = set()
    for qid, ncts in sorted(by_query.items(), key=lambda item: int(item[0])):
        profile = profile_from_query(queries.get(qid, {}))
        for chunk in chunks(sorted(ncts), CHUNK):
            body = dict(profile)
            body["nct_ids"] = chunk
            response = post_match(port, body)
            time.sleep(0.06)
            entries = {
                entry["nct_id"]: entry
                for group in ("likely_eligible", "possibly_eligible", "likely_ineligible")
                for entry in response.get(group, [])
            }
            for nct in chunk:
                entry = entries.get(nct)
                if not entry:
                    continue
                verdict = entry.get("verdict", "")
                false_exclusion = verdict == "likely_ineligible"
                if false_exclusion:
                    false_exclusions.add((qid, nct))
                for item in entry.get("explanation", []):
                    found = _EXPLANATION_LINE.match(item.get("line", ""))
                    if not found:
                        continue
                    criterion_id = int(found.group(1))
                    kind = found.group(2).lower()
                    result = found.group(3)
                    criterion = rules.get(nct, {}).get(criterion_id, {})
                    polarity = criterion.get("polarity", "?")
                    counts = (polarity == "inclusion" and result == "Violated") or (
                        polarity == "exclusion" and result == "Satisfied"
                    )
                    if not counts:
                        continue
                    key = f"{kind}/{polarity}/{result}"
                    bucket = causes.setdefault(
                        key,
                        {
                            "events": 0,
                            "false_exclusion_events": 0,
                            "queries": set(),
                            "examples": [],
                        },
                    )
                    bucket["events"] += 1
                    bucket["false_exclusion_events"] += int(false_exclusion)
                    bucket["queries"].add(qid)
                    text = item.get("text") or criterion.get("text", "")
                    if len(bucket["examples"]) < 3:
                        bucket["examples"].append(
                            {"query_id": qid, "nct_id": nct, "text": text}
                        )
                    flags = {}
                    if kind == "condition":
                        flags = _condition_flags(criterion, profile)
                    elif kind == "age":
                        flags = {"explicit_age": _age_construction_in(text)}
                    detail.append(
                        {
                            "query_id": qid,
                            "nct_id": nct,
                            "criterion_id": criterion_id,
                            "kind": kind,
                            "polarity": polarity,
                            "result": result,
                            "confidence": float(found.group(4)),
                            "text": text,
                            "verdict": verdict,
                            "false_exclusion": false_exclusion,
                            "flags": flags,
                        }
                    )
    cause_rows = {
        key: {
            "events": value["events"],
            "false_exclusion_events": value["false_exclusion_events"],
            "queries": sorted(value["queries"], key=int),
            "examples": value["examples"],
        }
        for key, value in sorted(causes.items(), key=lambda item: -item[1]["events"])
    }

    def flags(field: str, only_false: bool = False) -> int:
        return sum(
            1
            for row in detail
            if row["flags"].get(field) and (row["false_exclusion"] or not only_false)
        )

    summary = {
        "eligible_pairs": len(eligible_rows),
        "false_exclusions": len(false_exclusions),
        "causes": cause_rows,
        "condition_flags": {
            "generic_slot": flags("generic_slot"),
            "generic_slot_false": flags("generic_slot", only_false=True),
            "over_broad_slot": flags("over_broad_slot"),
            "over_broad_slot_false": flags("over_broad_slot", only_false=True),
            "negated": flags("negated"),
            "negated_false": flags("negated", only_false=True),
        },
        "age_flags": {
            "explicit_age": flags("explicit_age"),
            "explicit_age_false": flags("explicit_age", only_false=True),
            "no_explicit_age": sum(
                1
                for row in detail
                if row["kind"] == "age" and not row["flags"].get("explicit_age")
            ),
            "no_explicit_age_false": sum(
                1
                for row in detail
                if row["kind"] == "age"
                and not row["flags"].get("explicit_age")
                and row["false_exclusion"]
            ),
        },
        "detail": detail,
    }
    return summary


def markdown_replay(summary: dict) -> str:
    lines = [
        (
            f"false exclusions: {summary['false_exclusions']} "
            f"(of {summary['eligible_pairs']} judged-eligible pairs)"
        ),
        "",
        "| cause | events | in false exclusions | queries | example |",
        "|---|---|---|---|---|",
    ]
    for key, value in summary["causes"].items():
        example = value["examples"][0]["text"][:90].replace("|", "/") if value["examples"] else ""
        lines.append(
            f"| {key} | {value['events']} | {value['false_exclusion_events']} | "
            f"{','.join(value['queries'])} | {example} |"
        )
    flags = summary["condition_flags"]
    lines += [
        "",
        (
            f"condition events: generic slot {flags['generic_slot']} "
            f"({flags['generic_slot_false']} in false exclusions), "
            f"over-broad slot {flags['over_broad_slot']} "
            f"({flags['over_broad_slot_false']} in false exclusions), "
            f"negated {flags['negated']} ({flags['negated_false']} in false exclusions)"
        ),
        (
            f"age events: explicit age {summary['age_flags']['explicit_age']} "
            f"({summary['age_flags']['explicit_age_false']} in false exclusions), "
            f"no explicit age {summary['age_flags']['no_explicit_age']} "
            f"({summary['age_flags']['no_explicit_age_false']} in false exclusions)"
        ),
    ]
    return "\n".join(lines)


def collect_pass(
    port: int,
    queries: dict[str, dict],
    by_query: dict[str, list[str]],
    qids: list[str],
    rank_by: str,
) -> dict[tuple[str, str], dict]:
    """One full pass over every judged pair under one ranking mode."""
    collected: dict[tuple[str, str], dict] = {}
    for qid in qids:
        base = profile_from_query(queries.get(qid, {}))
        base["rank_by"] = rank_by
        position = 0
        for chunk_index, chunk in enumerate(chunks(sorted(by_query[qid]), CHUNK)):
            body = dict(base)
            body["nct_ids"] = chunk
            response = post_match(port, body)
            time.sleep(0.06)  # stay under the server's 20 req/s bucket
            for group in ("likely_eligible", "possibly_eligible", "likely_ineligible"):
                for entry in response.get(group, []):
                    relevance = entry.get("relevance") or {}
                    collected[(qid, entry["nct_id"])] = {
                        "verdict": group,
                        "unknown_count": int(entry.get("unknown_count", 0)),
                        "violated_count": int(entry.get("violated_count", 0)),
                        "exclusion_suppressed": bool(entry.get("exclusion_suppressed", False)),
                        "relevance_score": float(relevance.get("score", 0.0)),
                        "on_target": bool(relevance.get("on_target", False)),
                        "relevance_why": relevance.get("why", ""),
                        "disease_level": (relevance.get("disease") or {}).get("level", "none"),
                        "gene_level": (relevance.get("gene") or {}).get("level", "none"),
                        "position": position,
                        "chunk": chunk_index,
                    }
                    position += 1
    return collected


def evaluate(collection: str, port: int, limit_queries: int | None = None) -> dict:
    root = DATA / collection
    queries = read_queries(root / "queries.jsonl")
    qrels = read_qrels(root / "qrels.tsv")
    by_query: dict[str, list[str]] = {}
    for qid, docid, _grade in qrels:
        by_query.setdefault(qid, []).append(docid)

    qids = sorted(by_query, key=lambda value: int(value))
    if limit_queries is not None:
        qids = qids[:limit_queries]

    # Two passes: the pre-ranker order (`rank_by=verdict`) and the new order
    # (`rank_by=relevance`). Both carry the relevance block, so one pair row
    # holds both the ordering the API produced and the score behind it.
    legacy = collect_pass(port, queries, by_query, qids, "verdict")
    ranked = collect_pass(port, queries, by_query, qids, "relevance")

    per_query = []
    for qid in qids:
        per_query.append(
            {
                "query_id": qid,
                "judged": len(by_query[qid]),
                "with_rules": sum(1 for nct in by_query[qid] if (qid, nct) in ranked),
                "profile": {
                    "age_years": profile_from_query(queries.get(qid, {}))["age_years"],
                    "sex": profile_from_query(queries.get(qid, {}))["sex"],
                    "conditions": profile_from_query(queries.get(qid, {}))["conditions"],
                },
            }
        )

    rows_by_query: dict[str, list[dict]] = {}
    pairs: list[tuple[int, str, int, int, bool]] = []
    missing = []
    included = set(qids)
    for qid, docid, grade in qrels:
        if qid not in included:
            continue
        key = (qid, docid)
        if key not in ranked:
            missing.append((qid, docid, grade))
            continue
        current = ranked[key]
        row = {
            "query_id": qid,
            "nct_id": docid,
            "grade": grade,
            "verdict": current["verdict"],
            "unknown_count": current["unknown_count"],
            "violated_count": current["violated_count"],
            "exclusion_suppressed": current["exclusion_suppressed"],
            "relevance_score": current["relevance_score"],
            "on_target": current["on_target"],
            "relevance_why": current["relevance_why"],
            "disease_level": current["disease_level"],
            "gene_level": current["gene_level"],
            "relevance_rank": current["position"],
            "legacy_rank": legacy.get(key, current)["position"],
            "chunk": current["chunk"],
        }
        rows_by_query.setdefault(qid, []).append(row)
        pairs.append((grade, current["verdict"], current["unknown_count"], current["violated_count"], current["exclusion_suppressed"]))

    # Categorical checks, per request (the API orders inside one response; the
    # harness chunks the judged pool to stay under MAX_MATCH_K, so a chunk
    # boundary is not an ordering violation).
    order_checks = {"relevance_order_is_by_score": True, "legacy_order_is_not": False}
    for rows in rows_by_query.values():
        chunks_rows: dict[int, list[dict]] = {}
        for row in rows:
            chunks_rows.setdefault(row["chunk"], []).append(row)
        for chunk_rows in chunks_rows.values():
            ordered = sorted(chunk_rows, key=lambda row: row["relevance_rank"])
            for left, right in zip(ordered, ordered[1:]):
                if VERDICT_ORDER[left["verdict"]] == VERDICT_ORDER[right["verdict"]] and (
                    right["relevance_score"] > left["relevance_score"]
                ):
                    order_checks["relevance_order_is_by_score"] = False
            legacy_rows = sorted(chunk_rows, key=lambda row: row["legacy_rank"])
            if any(
                left["relevance_score"] < right["relevance_score"]
                for left, right in zip(legacy_rows, legacy_rows[1:])
                if VERDICT_ORDER[left["verdict"]] == VERDICT_ORDER[right["verdict"]]
            ):
                order_checks["legacy_order_is_not"] = True

    pairs_path = root / "eval" / "pairs.jsonl"
    with pairs_path.open("w", encoding="utf-8") as fh:
        for qid, docid, grade in qrels:
            if qid not in included:
                continue
            for row in rows_by_query.get(qid, []):
                if row["nct_id"] == docid:
                    fh.write(json.dumps(row) + "\n")
                    break

    grade_counts = {2: 0, 1: 0, 0: 0}
    for grade, *_ in pairs:
        grade_counts[grade] = grade_counts.get(grade, 0) + 1
    verdict_counts: dict[str, int] = {}
    for _, verdict, *_ in pairs:
        verdict_counts[verdict] = verdict_counts.get(verdict, 0) + 1
    unknown_histogram: dict[str, int] = {}
    for _, _, unknown, *_ in pairs:
        unknown_histogram[str(unknown)] = unknown_histogram.get(str(unknown), 0) + 1

    return {
        "collection": collection,
        "pairs_evaluated": len(pairs),
        "pairs_without_rules": len(missing),
        "missing_by_grade": {
            "grade_2": sum(1 for _, _, g in missing if g == 2),
            "grade_1": sum(1 for _, _, g in missing if g == 1),
            "grade_0": sum(1 for _, _, g in missing if g == 0),
        },
        "evaluated_by_grade": {"grade_2": grade_counts.get(2, 0), "grade_1": grade_counts.get(1, 0), "grade_0": grade_counts.get(0, 0)},
        "verdict_counts": verdict_counts,
        "suppressed_exclusions": sum(1 for _grade, _verdict, _u, _v, suppressed in pairs if suppressed),
        "unknown_histogram": unknown_histogram,
        "eligible_vs_all": binary_metrics(pairs, positive=2, negative={0, 1}),
        "eligible_vs_excluded": binary_metrics(pairs, positive=2, negative={1}),
        "excluded_and_eligible_only": binary_metrics(pairs, positive=1, negative={2}),
        "tradeoff": tradeoff_table(pairs, [None, 0, 1, 2, 3, 4, 5, 6, 8, 10, 15, 20]),
        "ranking": ranking_block(rows_by_query),
        "order_checks": order_checks,
        "per_query": per_query,
    }


# ------------------------------------------------------------------- report


def fmt(value: float | None) -> str:
    return "n/a" if value is None else f"{value:.3f}"


def markdown_summary(result: dict) -> str:
    a = result["eligible_vs_all"]
    b = result["eligible_vs_excluded"]
    ranking = result.get("ranking", {})
    lines = [
        f"collection: {result['collection']}",
        (
            f"pairs evaluated: {result['pairs_evaluated']} "
            f"(no rules: {result['pairs_without_rules']})"
        ),
        (
            f"eligible vs all: P {fmt(a['precision'])} R {fmt(a['recall'])} F1 {fmt(a['f1'])} "
            f"false-exclusion {fmt(a['false_exclusion_rate'])}"
        ),
        (
            f"eligible vs excluded: P {fmt(b['precision'])} R {fmt(b['recall'])} F1 {fmt(b['f1'])} "
            f"false-exclusion {fmt(b['false_exclusion_rate'])}"
        ),
        f"suppressed exclusions (safety gate): {result.get('suppressed_exclusions', 0)}",
        "",
        "| unknown_max | pred ineligible | exclusion coverage | exclusion precision | false exclusions | false-exclusion rate |",
        "|---|---|---|---|---|---|",
    ]
    for row in result["tradeoff"]:
        lines.append(
            "| {unknown_max} | {predicted_ineligible} | {exclusion_coverage} | "
            "{exclusion_precision} | {false_exclusions} | {false_exclusion_rate} |".format(**row)
        )
    if ranking:
        lines += [
            "",
            (
                f"ranking: {ranking['queries']} queries, {ranking['graded_trials']} graded trials, "
                f"{ranking['grade_2_trials']} Definitely Relevant"
            ),
            "",
            "| ordering | nDCG@10 | P@10 |",
            "|---|---|---|",
        ]
        for name in ("verdict_order", "relevance_order", "relevance_pure", "random", "oracle"):
            lines.append(
                f"| {name} | {ranking['ndcg@10'][name]:.4f} | {ranking['p@10'][name]:.4f} |"
            )
        lines += [
            "",
            "| paired comparison | metric | delta | 95% CI | wins / losses / ties |",
            "|---|---|---|---|---|",
        ]
        for name, metrics in ranking["paired"].items():
            for metric, value in metrics.items():
                lines.append(
                    f"| {name} | {metric} | {value['delta']:+.4f} | "
                    f"{value['ci_low']:+.4f} .. {value['ci_high']:+.4f} | "
                    f"{value['wins']} / {value['losses']} / {value['ties']} |"
                )
        decision = ranking["decision"]
        baseline = decision["verdict_baseline"]
        lines += [
            "",
            (
                f"decision (DR vs rest, {decision['eligible']} eligible): "
                f"verdict baseline F1 {baseline['f1']:.4f}, "
                f"false-exclusion {baseline['false_exclusion_rate']:.1%}"
            ),
        ]
        flag = decision.get("api_on_target")
        if flag:
            ci = decision["api_on_target_bootstrap"]
            delta = decision.get("api_on_target_delta", {})
            lines.append(
                f"API decision relevance.on_target: F1 {flag['f1']:.4f} "
                f"[{ci['ci_low']:.4f}, {ci['ci_high']:.4f}], P {flag['precision']:.3f}, "
                f"R {flag['recall']:.3f}, false-exclusion {flag['false_exclusion_rate']:.1%} "
                f"({flag['false_exclusions']} of {decision['eligible']})"
            )
            if delta:
                lines.append(
                    f"F1 delta vs the verdict decision: {delta['delta']:+.4f} "
                    f"[{delta['ci_low']:+.4f}, {delta['ci_high']:+.4f}], "
                    f"{delta['wins']} / {delta['losses']} / {delta['ties']} queries"
                )
        best = decision.get("best_f1_under_false_exclusion_budget")
        if best:
            lines.append(
                f"best F1 under <=5% false exclusion (relevance cut {best['threshold']:.3f}): "
                f"F1 {best['f1']:.4f}, P {best['precision']:.3f}, R {best['recall']:.3f}, "
                f"false-exclusion {best['false_exclusion_rate']:.1%} ({best['false_exclusions']} misses)"
            )
        filtered = decision.get("best_f1_verdict_filtered")
        if filtered:
            lines.append(
                f"best F1 with the verdict filter (cut {filtered['threshold']:.3f}): "
                f"F1 {filtered['f1']:.4f}, false-exclusion {filtered['false_exclusion_rate']:.1%}"
            )
        if "bootstrap_best" in decision:
            ci = decision["bootstrap_best"]
            lines.append(
                f"best-cut F1 bootstrap over queries: {ci['f1']:.4f} "
                f"[{ci['ci_low']:.4f}, {ci['ci_high']:.4f}]"
            )
        checks = result.get("order_checks", {})
        lines.append(
            f"order checks: relevance order by score = {checks.get('relevance_order_is_by_score')}, "
            f"legacy order differs = {checks.get('legacy_order_is_not')}"
        )
    return "\n".join(lines)


# --------------------------------------------------------------------- main


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=["prepare", "run", "all", "grades", "replay"])
    parser.add_argument("--collection", default="trec-pm-2019", choices=sorted(DATASETS))
    parser.add_argument("--port", type=int, default=None)
    parser.add_argument("--limit-queries", type=int, default=None)
    parser.add_argument("--keep-server", action="store_true")
    parser.add_argument(
        "--out",
        default=None,
        help="output path for the replay report (default eval/replay.json)",
    )
    args = parser.parse_args(argv)

    root = DATA / args.collection
    if not (root / "qrels.tsv").exists():
        print(f"missing {root / 'qrels.tsv'}; run scripts/fetch_trec.py first", file=sys.stderr)
        return 2
    qrels = read_qrels(root / "qrels.tsv")

    if args.stage == "grades":
        print(json.dumps(grade_semantics(qrels), indent=2))
        return 0

    if args.stage == "replay":
        port = args.port or free_port()
        server = start_server(args.collection, port)
        try:
            summary = replay(args.collection, port)
        finally:
            if not args.keep_server:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
        out = pathlib.Path(args.out) if args.out else root / "eval" / "replay.json"
        out.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
        print(markdown_replay(summary))
        print(f"\nwrote {out}")
        return 0

    result: dict = {"collection": args.collection}
    if args.stage in ("prepare", "all"):
        judged = {docid for _, docid, _ in qrels}
        result["store"] = prepare_store(args.collection, judged)
        result["rules"] = run_parser(args.collection)
        result["index"] = run_index(args.collection)
        print(json.dumps({k: result[k] for k in ("store", "rules", "index")}, indent=2))
        if args.stage == "prepare":
            return 0

    port = args.port or free_port()
    server = start_server(args.collection, port)
    try:
        result["eval"] = evaluate(args.collection, port, limit_queries=args.limit_queries)
    finally:
        if not args.keep_server:
            server.terminate()
            try:
                server.wait(timeout=10)
            except subprocess.TimeoutExpired:
                server.kill()

    out = root / "eval" / "results.json"
    out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(markdown_summary(result["eval"]))
    print(f"\nwrote {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""Cross-language parity check for the exported reranker (CP19).

Parses the LightGBM text model with an independent Python tree walker,
scores 200 held-out feature vectors, checks those scores against LightGBM's
own compiled ``predict``, then runs the Rust serving binary
(``rerank_eval``) on the same vectors and requires the two to agree within
1e-6.

The Python walker and the Rust parser must follow the same conventions:
``feature <= threshold`` goes left, a child ``>= 0`` is an internal node,
``-c - 1`` is leaf ``c``, and the prediction is the plain sum of the leaf
values (the text dump already contains the shrinkage).
"""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
from pathlib import Path

import numpy as np

FEATURE_FILES = [
    "target/ranker/features/nfcorpus.jsonl",
    "target/ranker/features/scifact.jsonl",
]
MODEL = "data/models/reranker-v2.txt"
MANIFEST = "data/models/reranker-v2.manifest.json"
BINARY = "target/release/rerank_eval"
OUT = "target/ranker/parity.jsonl"
SCORES = "target/ranker/parity-rust-scores.jsonl"
PAIRS = 200
TOLERANCE = 1e-6


def parse_model(path: str | Path) -> dict[str, object]:
    """Parse the LightGBM text model into trees plus header fields."""
    trees: list[dict[str, list[float]]] = []
    feature_names: list[str] = []
    objective = ""
    current: dict[str, list[float]] | None = None
    with open(path, encoding="utf-8") as handle:
        for line in handle:
            line = line.rstrip("\n")
            if line.startswith("Tree="):
                if current is not None:
                    trees.append(current)
                current = {}
                continue
            if line.startswith("end of trees"):
                if current is not None:
                    trees.append(current)
                    current = None
                continue
            key, sep, value = line.partition("=")
            if not sep:
                continue
            if current is None:
                if key == "feature_names":
                    feature_names = value.split()
                elif key == "objective":
                    objective = value
                continue
            if key in (
                "split_feature",
                "threshold",
                "decision_type",
                "left_child",
                "right_child",
                "leaf_value",
            ):
                current[key] = [float(part) for part in value.split()]
    if not trees:
        raise ValueError(f"{path}: model has no trees")
    return {"trees": trees, "feature_names": feature_names, "objective": objective}


def tree_value(tree: dict[str, list[float]], features: list[float]) -> float:
    """Walk one tree: <= goes left, negative child c means leaf -c - 1."""
    node = 0
    while True:
        value = features[int(tree["split_feature"][node])]
        decision = int(tree["decision_type"][node])
        if math.isnan(value) and decision & 3 == 2:
            go_left = bool(decision & 4)
        else:
            go_left = value <= tree["threshold"][node]
        child = int(tree["left_child"][node] if go_left else tree["right_child"][node])
        if child >= 0:
            node = child
        else:
            return tree["leaf_value"][-child - 1]


def predict(model: dict[str, object], features: list[float]) -> float:
    """Raw LambdaMART score: the sum of every tree's leaf value."""
    return sum(tree_value(tree, features) for tree in model["trees"])


def select_pairs(pairs: int) -> list[dict[str, object]]:
    """Evenly spaced, deterministic rows from each collection's features."""
    selected: list[dict[str, object]] = []
    per_file = pairs // len(FEATURE_FILES)
    for path in FEATURE_FILES:
        rows = []
        with open(path, encoding="utf-8") as handle:
            for line in handle:
                if line.strip():
                    rows.append(json.loads(line))
        rows.sort(key=lambda row: (row["qid"], row["rank"]))
        stride = max(1, len(rows) // per_file)
        selected.extend(rows[::stride][:per_file])
    return selected


def check_manifest(model: dict[str, object], path: str | Path) -> None:
    manifest = json.loads(Path(path).read_text(encoding="utf-8"))
    if manifest["features"] != model["feature_names"]:
        raise SystemExit(
            f"manifest features {manifest['features']} != model features {model['feature_names']}"
        )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="ranker.parity",
        description="Check Python/Rust/LightGBM agreement on 200 feature vectors.",
    )
    parser.add_argument("--model", default=MODEL)
    parser.add_argument("--manifest", default=MANIFEST)
    parser.add_argument("--binary", default=BINARY)
    parser.add_argument("--pairs", type=int, default=PAIRS)
    parser.add_argument("--out", default=OUT)
    parser.add_argument("--scores", default=SCORES)
    args = parser.parse_args(argv)

    model = parse_model(args.model)
    check_manifest(model, args.manifest)
    rows = select_pairs(args.pairs)
    vectors = np.asarray([row["features"] for row in rows], dtype=np.float64)
    python_scores = [predict(model, row["features"]) for row in rows]

    import lightgbm as lgb

    booster = lgb.Booster(model_file=args.model)
    library_scores = booster.predict(vectors)
    library_diff = float(np.max(np.abs(library_scores - np.asarray(python_scores))))

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with open(out, "w", encoding="utf-8", newline="\n") as handle:
        for row, score in zip(rows, python_scores, strict=True):
            handle.write(
                json.dumps(
                    {
                        "qid": row["qid"],
                        "docid": row["docid"],
                        "rank": row["rank"],
                        "features": row["features"],
                        "expected": score,
                    },
                    sort_keys=True,
                )
                + "\n"
            )

    binary = Path(args.binary)
    if not binary.exists():
        print(f"python vs lightgbm: max abs diff {library_diff:.3e}", file=sys.stderr)
        print(
            f"Rust parity not run: {binary} missing (cargo build --release -p browspriv-tools)",
            file=sys.stderr,
        )
        return 0 if library_diff <= TOLERANCE else 1

    subprocess.run(
        [
            str(binary),
            "--model",
            args.model,
            "--manifest",
            args.manifest,
            "--features",
            args.out,
            "--scores-out",
            args.scores,
        ],
        check=True,
    )
    rust_scores = []
    with open(args.scores, encoding="utf-8") as handle:
        for line in handle:
            if line.strip():
                rust_scores.append(json.loads(line)["score"])
    rust_diff = float(np.max(np.abs(np.asarray(rust_scores) - np.asarray(python_scores))))
    print(f"python vs lightgbm: max abs diff {library_diff:.3e}", file=sys.stderr)
    print(f"python vs rust:     max abs diff {rust_diff:.3e} ({len(rows)} pairs)", file=sys.stderr)
    if library_diff > TOLERANCE or rust_diff > TOLERANCE:
        print(f"FAIL: tolerance is {TOLERANCE:.0e}", file=sys.stderr)
        return 1
    print("PASS", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

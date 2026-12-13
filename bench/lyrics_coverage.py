"""Recompute the serial lookup models from the anonymous CSV, without network access."""
import csv
import math
import statistics
from collections import Counter, defaultdict
from pathlib import Path

sample = Path(__file__).resolve().parents[1] / "ui/tests/public-coverage.csv"
routes = defaultdict(list)


def combine(first, second):
    kind, latency = first
    if kind in {"line", "word", "instrumental"}:
        return first
    other, delay = second
    if other in {"line", "word", "instrumental", "plain"}:
        kind = other
    return kind, latency + delay


with sample.open() as stream:
    for row in csv.DictReader(stream):
        yt = row["youtube"], int(row["youtube_ms"])
        old = row["old_lr_proxy"], int(row["old_lr_ms"])
        lr = row["new_lr"], int(row["new_lr_ms"])
        routes["YouTube"].append(yt)
        routes["Prior LR proxy"].append(old)
        routes["LRCLIB"].append(lr)
        routes["Prior combined proxy"].append(combine(yt, old))
        routes["Auto"].append(combine(yt, lr))
        routes["LR first"].append(combine(lr, yt))

for route, results in routes.items():
    times = sorted(t for _, t in results)
    print(route, dict(Counter(kind for kind, _ in results)),
          "mean", round(statistics.mean(times)), "p95", times[math.ceil(.95 * len(times)) - 1])

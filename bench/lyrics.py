"""Measure uninterrupted playback against source timestamps using the isolated bench harness."""
import json
import math
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import run


def distribution(values):
    if not values:
        return None
    values.sort()
    return dict(n=len(values), median=statistics.median(values),
                p95=values[math.ceil(.95 * len(values)) - 1], min=values[0], max=values[-1])


def summarize_trace(path):
    rows = []
    for line in path.read_text(errors="replace").splitlines():
        if line.startswith("CUES "):
            data = json.loads(line[5:])
            if isinstance(data, str):
                data = json.loads(data)
            rows.extend(data or [])
    # [event, now_ms, arrival_ms, backend_s, age_ms, estimate_s, index,
    #  cue_s, user_delay_ms, result_key]. Exclude the initial catch-up.
    arrivals = [r for r in rows if r[0] == "arrival"]
    cues = [r for r in rows if r[0] == "activation" and r[7] is not None and r[7] > 0]
    projected, settled = [], []
    for cue in cues:
        after = next((s for s in arrivals if s[1] > cue[1] and s[9] == cue[9]), None)
        if after:
            projected.append((after[3] - cue[7]) * 1000 - cue[8] - (after[1] - after[4] - cue[1]))
        end = next((s for s in rows if s[0] == "settled" and s[6] == cue[6]
                    and s[1] >= cue[1] and s[9] == cue[9]), None)
        if end:
            settled.append(end[1] - cue[1])
    return dict(age_ms=distribution([r[4] for r in arrivals[1:]]),
                activation_ms=distribution([(r[5] - r[7]) * 1000 - r[8] for r in cues]),
                next_sample_ms=distribution(projected), center_ms=distribution(settled))


if __name__ == "__main__":
    if subprocess.run(["pgrep", "-x", "auris"], stdout=subprocess.DEVNULL).returncode != 1:
        raise SystemExit("Quit Auris before measurement.")
    run.ensure_sink()
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "trace"
        instance = run.Instance(run.DEFAULT_BIN, True, True,
                                {"AURIS_BENCH_PLAY": "VyV54YwPAkk", "AURIS_BENCH_LYRICS": "1"},
                                log=path)
        try:
            first = instance.wait_mark("first_audio", 60)
            time.sleep(5)
            samples = run.sample(instance, 90, 2)
        finally:
            instance.close()
        results = summarize_trace(path)
        print(json.dumps(dict(first=first, summary=run.summarize(samples),
                              mean_cpu=statistics.mean(r["cpu_pct"] for r in samples),
                              trace=results), indent=2))
        if not results["activation_ms"]:
            raise SystemExit("No timed cues observed")

#!/usr/bin/env python3
"""Repeatable Auris benchmarks. See BENCHMARKS.md for methodology.

Usage:
  bench/run.py startup  [--runs 5] [--cold] [--anon]   # time to window / UI ready, idle memory
  bench/run.py playback [--seconds 120] [--video ID]    # time to first audio, memory/CPU while playing
  bench/run.py tray     [--seconds 120] [--video ID]    # playing with no window (closed to tray)
  bench/run.py navigate [--seconds 300] [--every 3]     # visit typical pages in a loop: memory growth

Long-run stability: playback/tray with --seconds 3600 --interval 30 --samples; the
summary's growth_mb_per_h is a least-squares slope over the second half of the run.

Each run is isolated from your normal Auris: private D-Bus session (no single-instance
clash, no MPRIS/tray on your desktop), its own data/cache dirs under a temp directory,
and audio to the PipeWire/Pulse null sink `auris_null` (created if missing). Signed-in
runs copy your stored session file into the temp dir (it never leaves your machine and
the temp dir is deleted afterwards); benchmark plays are not reported to YouTube.

Run benchmarks alone: PSS splits shared pages among every process mapping them, so another
Auris or WebKitGTK app (or a second benchmark) running at the same time lowers the figures.

--cold evicts the binary and every library it maps from the page cache before each run
(posix_fadvise DONTNEED; no root needed). Pages still mapped by another running process
(e.g. another WebKitGTK app) cannot be evicted, so close those for a true cold start.
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from memtree import measure, tree  # noqa: E402

DEFAULT_BIN = os.path.join(ROOT, "target", "release", "auris")
DEFAULT_VIDEO = "dQw4w9WgXcQ"
SINK = "auris_null"


def xdg(name, default):
    return os.environ.get(name) or os.path.expanduser(default)


REAL_DATA = os.path.join(xdg("XDG_DATA_HOME", "~/.local/share"), "auris")
REAL_CACHE = os.path.join(xdg("XDG_CACHE_HOME", "~/.cache"), "auris")


def ensure_sink():
    sinks = subprocess.run(["pactl", "list", "short", "sinks"], capture_output=True, text=True).stdout
    if SINK not in sinks:
        subprocess.run(["pactl", "load-module", "module-null-sink", f"sink_name={SINK}"], check=True, capture_output=True)


def evict(path):
    try:
        fd = os.open(path, os.O_RDONLY)
    except OSError:
        return
    try:
        os.posix_fadvise(fd, 0, 0, os.POSIX_FADV_DONTNEED)
    finally:
        os.close(fd)


def mapped_files(pids):
    files = set()
    for pid in pids:
        try:
            with open(f"/proc/{pid}/maps") as f:
                for line in f:
                    parts = line.split(None, 5)
                    if len(parts) == 6 and parts[5].startswith("/"):
                        files.add(parts[5].strip())
        except OSError:
            pass
    return files


class Instance:
    """One isolated app run."""

    def __init__(self, binary, signed_in, warm_solver, env_extra=(), args=(), log=None):
        self.dir = tempfile.mkdtemp(prefix="auris-bench-")
        data, cache = os.path.join(self.dir, "data"), os.path.join(self.dir, "cache")
        os.makedirs(os.path.join(data, "auris"), mode=0o700)
        os.makedirs(os.path.join(cache, "auris"), mode=0o700)
        if signed_in:
            src = os.path.join(REAL_DATA, "session")
            if not os.path.exists(src):
                sys.exit("no stored session: sign in to Auris first, or use --anon")
            shutil.copy2(src, os.path.join(data, "auris", "session"))
        if warm_solver and os.path.isdir(os.path.join(REAL_CACHE, "player")):
            shutil.copytree(os.path.join(REAL_CACHE, "player"), os.path.join(cache, "auris", "player"))
        env = dict(os.environ)
        env.update(
            XDG_DATA_HOME=data,
            XDG_CACHE_HOME=cache,
            AURIS_SECRET_BACKEND="file",
            AURIS_TIMING="1",
            AURIS_NO_REPORT="1",
            PULSE_SINK=SINK,
        )
        env.update(dict(env_extra))
        self.t0 = time.monotonic()
        self.proc = subprocess.Popen(
            ["dbus-run-session", "--", binary, *args],
            env=env, stdout=subprocess.PIPE, stderr=open(log, "w") if log else subprocess.DEVNULL, text=True, bufsize=1,
        )
        self.marks = {}
        os.set_blocking(self.proc.stdout.fileno(), False)

    def app_pid(self):
        for pid in tree(self.proc.pid):
            try:
                with open(f"/proc/{pid}/comm") as f:
                    if f.read().strip() == "auris":
                        return pid
            except OSError:
                pass
        return None

    def poll_marks(self):
        while True:
            line = self.proc.stdout.readline()
            if not line:
                return
            parts = line.split()
            if len(parts) == 3 and parts[0] == "AURIS_TIMING":
                # wall time since spawn (includes exec and dynamic loading) and in-process time
                self.marks[parts[1]] = {"wall_ms": round((time.monotonic() - self.t0) * 1000), "proc_ms": int(parts[2])}

    def wait_mark(self, name, timeout):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.poll_marks()
            if name in self.marks:
                return self.marks[name]
            if self.proc.poll() is not None:
                raise RuntimeError(f"app exited before '{name}'")
            time.sleep(0.01)
        raise TimeoutError(f"no '{name}' within {timeout}s")

    def close(self):
        pid = self.app_pid()
        if pid:
            try:
                os.kill(pid, 15)
            except OSError:
                pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        shutil.rmtree(self.dir, ignore_errors=True)


def cpu_ticks(pids):
    total = 0
    for pid in pids:
        try:
            with open(f"/proc/{pid}/stat") as f:
                fields = f.read().rsplit(")", 1)[1].split()
            total += int(fields[11]) + int(fields[12])
        except OSError:
            pass
    return total


def sample(inst, seconds, interval):
    """PSS and CPU of the app's process tree over time."""
    hz = os.sysconf("SC_CLK_TCK")
    rows, end = [], time.monotonic() + seconds
    pid = inst.app_pid()
    last_t, last_c = time.monotonic(), cpu_ticks(tree(pid))
    while time.monotonic() < end:
        time.sleep(interval)
        pids = tree(pid)
        m = measure(pid)
        now, c = time.monotonic(), cpu_ticks(pids)
        cpu = (c - last_c) / hz / (now - last_t) * 100
        last_t, last_c = now, c
        rows.append({"t": round(now - inst.t0, 1), "pss_mb": m["total_pss_mb"], "cpu_pct": round(cpu, 1),
                     "procs": {p["comm"]: round(p["pss_kb"] / 1024, 1) for p in m["procs"]}})
        inst.poll_marks()
    return rows


def slope_per_hour(rows):
    """Least-squares PSS slope over the second half (after warm-up), MB per hour."""
    half = rows[len(rows) // 2:]
    if len(half) < 3:
        return None
    ts, ys = [r["t"] for r in half], [r["pss_mb"] for r in half]
    mt, my = statistics.fmean(ts), statistics.fmean(ys)
    den = sum((t - mt) ** 2 for t in ts)
    return round(sum((t - mt) * (y - my) for t, y in zip(ts, ys)) / den * 3600, 1) if den else None


def summarize(rows):
    pss = [r["pss_mb"] for r in rows]
    cpu = [r["cpu_pct"] for r in rows]
    return {"pss_mb": {"min": min(pss), "median": statistics.median(pss), "max": max(pss), "first": pss[0], "last": pss[-1]},
            "growth_mb_per_h": slope_per_hour(rows),
            "cpu_pct": {"median": statistics.median(cpu), "max": max(cpu)},
            "last_breakdown": rows[-1]["procs"]}


def cmd_startup(a):
    results = []
    for i in range(a.runs):
        if a.cold:
            # Evict what a previous run mapped (binary, WebKit, GStreamer, GTK, ...).
            files = getattr(cmd_startup, "files", {a.bin})
            for f in files:
                evict(f)
        inst = Instance(a.bin, signed_in=not a.anon, warm_solver=True)
        try:
            inst.wait_mark("ui_ready", 60)
            time.sleep(a.settle)
            pid = inst.app_pid()
            cmd_startup.files = mapped_files(tree(pid)) | {a.bin}
            m = measure(pid)
            inst.poll_marks()
            r = {k: v["wall_ms"] for k, v in inst.marks.items()}
            r["idle_pss_mb"] = m["total_pss_mb"]
            r["breakdown"] = {p["comm"]: round(p["pss_kb"] / 1024, 1) for p in m["procs"]}
            results.append(r)
            print(f"run {i + 1}: " + json.dumps(r), file=sys.stderr)
        finally:
            inst.close()
        time.sleep(1)
    keys = [k for k in ("setup", "page_loaded", "ui_ready", "idle_pss_mb") if all(k in r for r in results)]
    return {"scenario": "startup", "cold": a.cold, "signed_in": not a.anon, "runs": results,
            "median": {k: statistics.median(r[k] for r in results) for k in keys}}


def cmd_playback(a, hidden=False):
    inst = Instance(a.bin, signed_in=True, warm_solver=not a.cold_solver, env_extra={"AURIS_BENCH_PLAY": a.video},
                    args=["--hidden"] if hidden else [])
    try:
        first = inst.wait_mark("first_audio", 120)
        rows = sample(inst, a.seconds, a.interval)
        return {"scenario": "tray" if hidden else "playback", "video": a.video, "first_audio_ms": first["wall_ms"],
                "marks": {k: v["wall_ms"] for k, v in inst.marks.items()}, "summary": summarize(rows),
                "samples": rows if a.samples else len(rows)}
    finally:
        inst.close()


def cmd_navigate(a):
    inst = Instance(a.bin, signed_in=True, warm_solver=True, env_extra={"AURIS_BENCH_NAV": str(a.every)})
    try:
        inst.wait_mark("ui_ready", 60)
        rows = sample(inst, a.seconds, a.interval)
        return {"scenario": "navigate", "every_s": a.every, "summary": summarize(rows), "samples": rows if a.samples else len(rows)}
    finally:
        inst.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("scenario", choices=["startup", "playback", "tray", "navigate"])
    ap.add_argument("--bin", default=DEFAULT_BIN)
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--cold", action="store_true", help="startup: evict files from the page cache first")
    ap.add_argument("--anon", action="store_true", help="startup: signed out")
    ap.add_argument("--settle", type=float, default=5, help="startup: seconds after UI ready before measuring")
    ap.add_argument("--video", default=DEFAULT_VIDEO)
    ap.add_argument("--seconds", type=float, default=120)
    ap.add_argument("--interval", type=float, default=5)
    ap.add_argument("--every", type=float, default=3, help="navigate: seconds per page")
    ap.add_argument("--cold-solver", action="store_true", help="playback: no cached challenge solver")
    ap.add_argument("--samples", action="store_true", help="include every sample in the output")
    ap.add_argument("--out", help="also write the JSON result here")
    a = ap.parse_args()
    if not os.path.exists(a.bin):
        sys.exit(f"{a.bin} not found: cargo build --release -p auris")
    ensure_sink()
    res = {"startup": cmd_startup, "playback": cmd_playback, "navigate": cmd_navigate, "tray": lambda a: cmd_playback(a, hidden=True)}[a.scenario](a)
    res["bin"] = os.path.relpath(a.bin, ROOT)
    res["bin_mb"] = round(os.path.getsize(a.bin) / 1e6, 1)
    out = json.dumps(res, indent=2)
    print(out)
    if a.out:
        with open(a.out, "w") as f:
            f.write(out + "\n")


if __name__ == "__main__":
    main()

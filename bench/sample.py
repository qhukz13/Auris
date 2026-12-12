#!/usr/bin/env python3
"""Launch a command (or attach to a PID) and sample its process tree over time.

Usage:
  sample.py [--seconds N] [--interval S] [--label L] [--csv FILE] -- CMD ARGS...
  sample.py [--seconds N] [--interval S] [--label L] [--csv FILE] --pid PID

Prints one line per sample (tree PSS/RSS in MB, process count, CPU% of one core
averaged over the interval) and a summary: PSS at the end, peak PSS, mean CPU.
A launched command is terminated (SIGTERM, then SIGKILL) when sampling ends.
"""
import argparse
import os
import signal
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from memtree import measure, tree  # noqa: E402

CLK = os.sysconf("SC_CLK_TCK")


def cpu_ticks(pids):
    total = 0
    for pid in pids:
        try:
            with open(f"/proc/{pid}/stat") as f:
                fields = f.read().rsplit(")", 1)[1].split()
            # utime, stime, cutime, cstime are fields 14-17 (1-based) -> 11..14 after comm
            total += sum(int(x) for x in fields[11:15])
        except OSError:
            pass
    return total


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seconds", type=float, default=60)
    ap.add_argument("--interval", type=float, default=5)
    ap.add_argument("--label", default="")
    ap.add_argument("--csv")
    ap.add_argument("--pid", type=int)
    ap.add_argument("cmd", nargs=argparse.REMAINDER)
    a = ap.parse_args()
    cmd = a.cmd[1:] if a.cmd and a.cmd[0] == "--" else a.cmd

    proc = None
    if a.pid:
        root = a.pid
    else:
        proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        root = proc.pid

    rows = []
    start = time.monotonic()
    prev_t, prev_ticks = start, cpu_ticks(tree(root))
    try:
        while time.monotonic() - start < a.seconds:
            time.sleep(a.interval)
            if proc and proc.poll() is not None:
                print(f"process exited with {proc.returncode}", file=sys.stderr)
                break
            now = time.monotonic()
            pids = tree(root)
            ticks = cpu_ticks(pids)
            cpu = 100.0 * (ticks - prev_ticks) / CLK / (now - prev_t)
            prev_t, prev_ticks = now, ticks
            m = measure(root)
            row = (round(now - start, 1), m["total_pss_mb"], m["total_rss_mb"], len(m["procs"]), round(cpu, 1))
            rows.append((row, m))
            print(f"t={row[0]:>6}s  PSS {row[1]:>7} MB  RSS {row[2]:>7} MB  procs {row[3]}  cpu {row[4]:>5}%", flush=True)
    finally:
        if proc:
            try:
                os.killpg(proc.pid, signal.SIGTERM)
                proc.wait(5)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

    if not rows:
        return
    last_row, last_m = rows[-1]
    peak = max(r[0][1] for r in rows)
    mean_cpu = sum(r[0][4] for r in rows) / len(rows)
    print(f"SUMMARY {a.label}: end PSS {last_row[1]} MB (RSS {last_row[2]} MB), peak PSS {peak} MB, mean cpu {mean_cpu:.1f}%")
    for p in last_m["procs"]:
        print(f'   {p["comm"]:<20} PSS {p["pss_kb"]/1024:7.1f} MB')
    if a.csv:
        new = not os.path.exists(a.csv)
        with open(a.csv, "a") as f:
            if new:
                f.write("label,t,pss_mb,rss_mb,procs,cpu_pct\n")
            for r, _ in rows:
                f.write(f"{a.label},{r[0]},{r[1]},{r[2]},{r[3]},{r[4]}\n")


if __name__ == "__main__":
    main()

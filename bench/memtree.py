#!/usr/bin/env python3
"""Memory of a process and all its descendants.

Usage: memtree.py PID [--json]

Reports per-process RSS and PSS (from /proc/PID/smaps_rollup) and the tree total.
PSS is the primary metric: it splits shared pages among the processes that map
them, so summing it over a tree does not double-count shared libraries the way
summing RSS does. Linux only. Reading smaps_rollup of your own processes needs
no privileges.
"""
import json
import os
import sys


def children_map():
    kids = {}
    for entry in os.listdir("/proc"):
        if not entry.isdigit():
            continue
        try:
            with open(f"/proc/{entry}/stat") as f:
                stat = f.read()
        except OSError:
            continue
        # comm may contain spaces/parens; ppid is the 2nd field after the last ')'
        ppid = int(stat.rsplit(")", 1)[1].split()[1])
        kids.setdefault(ppid, []).append(int(entry))
    return kids


def tree(root):
    kids = children_map()
    out, stack = [], [root]
    while stack:
        pid = stack.pop()
        out.append(pid)
        stack.extend(kids.get(pid, []))
    return out


def rollup(pid):
    vals = {}
    try:
        with open(f"/proc/{pid}/smaps_rollup") as f:
            for line in f:
                parts = line.split()
                if len(parts) >= 3 and parts[2] == "kB":
                    vals[parts[0].rstrip(":")] = int(parts[1])
        with open(f"/proc/{pid}/comm") as f:
            comm = f.read().strip()
    except OSError:
        return None
    return {"pid": pid, "comm": comm, "rss_kb": vals.get("Rss", 0), "pss_kb": vals.get("Pss", 0)}


def measure(root):
    procs = [r for r in (rollup(p) for p in tree(root)) if r]
    return {
        "procs": procs,
        "total_rss_mb": round(sum(p["rss_kb"] for p in procs) / 1024, 1),
        "total_pss_mb": round(sum(p["pss_kb"] for p in procs) / 1024, 1),
    }


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    m = measure(int(sys.argv[1]))
    if "--json" in sys.argv:
        print(json.dumps(m))
        return
    for p in m["procs"]:
        print(f'{p["pid"]:>8} {p["comm"]:<20} RSS {p["rss_kb"]/1024:7.1f} MB  PSS {p["pss_kb"]/1024:7.1f} MB')
    print(f'TOTAL RSS {m["total_rss_mb"]} MB  PSS {m["total_pss_mb"]} MB')


if __name__ == "__main__":
    main()

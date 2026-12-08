"""Per-command latency of the Rust CLI on a real phone (3 runs each, median).

Usage: python3 scripts/bench_latency.py <binary> [--daemon]
"""
import json
import statistics
import subprocess
import sys
import time

B = sys.argv[1]
ART = str(__import__("pathlib").Path(__file__).resolve().parent.parent / "artifacts")
CMDS = [
    ["status"],
    ["read"],
    ["read", "--interactive"],
    ["screenshot", "-o", f"{ART}/bench-s.png"],
    ["observe", "-o", f"{ART}/bench-o.png"],
    ["observe", "--som", "-o", f"{ART}/bench-som.png"],
    ["--allow-control", "key", "home"],
    ["--allow-control", "tap", "540", "1300"],
    ["locate", "Play 스토어 앱"],
]


def run(cmd):
    t = time.perf_counter()
    p = subprocess.run([B, *cmd], capture_output=True, text=True, timeout=120)
    dt = time.perf_counter() - t
    try:
        ok = json.loads(p.stdout or p.stderr).get("ok", True)
    except Exception:
        ok = False
    return dt, ok


rows = []
for cmd in CMDS:
    times, oks = [], []
    for _ in range(3):
        dt, ok = run(cmd)
        times.append(dt)
        oks.append(ok)
    rows.append((" ".join(cmd), statistics.median(times), all(oks)))
    print(f"{' '.join(cmd)[:48]:<48} median {statistics.median(times):5.2f}s  runs {[round(x, 2) for x in times]}  ok={all(oks)}", flush=True)

#!/usr/bin/env python3
"""데몬 경유 observe 지연 중앙값: 두 실행 파일(이전·이후)을 같은 조건으로 번갈아 잰다.

usage: python3 scripts/bench_observe.py OLD_BIN NEW_BIN [--n 7] [--out docs/bench-speed/observe.json]
각 실행 파일마다 별도 런타임 폴더로 데몬을 띄우고, CLI observe(--elements ax, 이미지 파일 없음)를 N회 재고 데몬을 끈다.
"""
import argparse, json, os, statistics, subprocess, sys, tempfile, time


def run(bin_, rt, *args, timeout=60):
    env = dict(os.environ, AGENT_GALAXY_RUNTIME_DIR=rt)
    return subprocess.run([bin_, *args], env=env, capture_output=True, text=True, timeout=timeout)


def bench(bin_, n):
    rt = tempfile.mkdtemp(prefix="ag-bench-")
    env = dict(os.environ, AGENT_GALAXY_RUNTIME_DIR=rt)
    d = subprocess.Popen([bin_, "daemon", "start"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(40):
        if '"running":true' in run(bin_, rt, "daemon", "status").stdout.replace(" ", ""):
            break
        time.sleep(0.25)
    run(bin_, rt, "observe", "--elements", "ax")  # warm the helper
    times = []
    for _ in range(n):
        t = time.perf_counter()
        r = run(bin_, rt, "observe", "--elements", "ax")
        dt = time.perf_counter() - t
        ok = r.returncode == 0 and '"ok":true' in r.stdout.replace(" ", "")
        times.append(round(dt, 3) if ok else None)
    run(bin_, rt, "daemon", "stop")
    d.wait(timeout=10)
    good = [x for x in times if x is not None]
    return {"bin": bin_, "times_s": times, "median_s": round(statistics.median(good), 3) if good else None, "failures": times.count(None)}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("old"); ap.add_argument("new")
    ap.add_argument("--n", type=int, default=7)
    ap.add_argument("--out", default="docs/bench-speed/observe.json")
    a = ap.parse_args()
    res = {"when": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "n": a.n, "old": bench(a.old, a.n), "new": bench(a.new, a.n)}
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    with open(a.out, "w") as f:
        json.dump(res, f, ensure_ascii=False, indent=2)
    print(json.dumps({"old_median_s": res["old"]["median_s"], "new_median_s": res["new"]["median_s"],
                      "old_fail": res["old"]["failures"], "new_fail": res["new"]["failures"]}))


if __name__ == "__main__":
    sys.exit(main())

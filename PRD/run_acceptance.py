#!/usr/bin/env python3
"""acceptance.json의 check_command를 저장소 루트에서 차례로 돌려 통과 수를 보인다.

acceptance.json은 읽기만 한다(passes·evidence 기록은 사람이/골 세션이 따로).
usage: python3 PRD/run_acceptance.py [--only AC-02,AC-11.1] [--timeout 900] [--json]
종료 코드: 전부 통과 0, 하나라도 실패 1.
"""
import argparse, json, os, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def selected(aid: str, only: list[str]) -> bool:
    if not only:
        return True
    return any(aid == o or aid.startswith(o + ".") for o in only)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="")
    ap.add_argument("--timeout", type=int, default=900)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    only = [x.strip() for x in a.only.split(",") if x.strip()]
    items = json.loads((ROOT / "PRD" / "acceptance.json").read_text())
    items = [x for x in items if selected(x["id"], only)]
    env = dict(os.environ)
    env["PATH"] = f"{ROOT / 'target' / 'release'}:{env.get('PATH', '')}"
    results = []
    for it in items:
        t0 = time.time()
        try:
            p = subprocess.run(["bash", "-c", it["check_command"]], cwd=ROOT, env=env,
                               capture_output=True, text=True, timeout=a.timeout)
            code, tail = p.returncode, (p.stdout + p.stderr).strip().splitlines()[-3:]
        except subprocess.TimeoutExpired:
            code, tail = 124, ["timeout"]
        ok = code == 0
        results.append({"id": it["id"], "ok": ok, "exit": code, "s": round(time.time() - t0, 1), "tail": tail})
        print(f"{'PASS' if ok else 'FAIL'} {it['id']} exit={code} {results[-1]['s']}s" + ("" if ok else "  " + " | ".join(tail)[:300]), flush=True)
    passed = sum(r["ok"] for r in results)
    if a.json:
        print(json.dumps(results, ensure_ascii=False))
    print(f"{passed}/{len(results)} passed")
    return 0 if passed == len(results) else 1


if __name__ == "__main__":
    sys.exit(main())

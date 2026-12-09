#!/usr/bin/env python3
"""훅 유무 비교 시험: 같은 폰 작업을 Claude Code 헤드리스(`claude -p`)로 '훅 있음'·'훅 없음' 각 N회 돌려
도구 호출 수·한 단계 조작 호출 수·script 사용 여부·벽시계를 잰다.

조건 차이는 하나뿐이다: 훅 없음은 AGENT_GALAXY_NUDGE_THRESHOLD=100000(권유가 절대 안 나옴), 훅 있음은 기본값 3.
플러그인(스킬·MCP)·모델·프롬프트·작업 폴더 구조는 같다. 회차마다 폰을 홈 화면으로 돌린다.

usage: python3 scripts/eval_codemode_hook.py [--n 3] [--out docs/eval-codemode-hook] [--model sonnet]
필요: 폰 잠금 해제·충전, `agent-galaxy ready`가 ready:true. 결과: <out>/<condition>-<i>.json ; summary: <out>-summary.json (kept outside <out>/ so <out>/*.json are runs only)
"""
import argparse, json, os, subprocess, sys, tempfile, time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "plugin" / "agent-galaxy" / "hooks"))
from codemode_nudge import classify  # noqa: E402  (same classifier as the hook)

TASK = ("연결된 안드로이드 폰에서 유튜브 앱으로 'Claude Code'를 검색하고, 결과에서 광고가 아닌 첫 번째 영상을 열어 "
        "영상이 열렸는지 확인한 뒤 그 영상 제목(보이면)과 확인 근거를 한 줄로 알려줘. agent-galaxy를 써.")


def ready() -> bool:
    try:
        out = subprocess.run(["agent-galaxy", "ready"], capture_output=True, text=True, timeout=60).stdout
        return json.loads(out).get("ready") is True
    except Exception:
        return False


def one_run(cond: str, i: int, out_dir: Path, model: str | None) -> dict:
    subprocess.run(["agent-galaxy", "--allow-control", "home"], capture_output=True, timeout=30)
    env = dict(os.environ)
    env["AGENT_GALAXY_NUDGE_THRESHOLD"] = "3" if cond == "hook" else "100000"
    with tempfile.TemporaryDirectory(prefix=f"ag-eval-{cond}-") as wd:
        state = Path(wd) / "rt"
        state.mkdir()
        env["AGENT_GALAXY_RUNTIME_DIR"] = str(state)
        cmd = ["claude", "-p", TASK, "--output-format", "stream-json", "--verbose",
               "--permission-mode", "bypassPermissions"]
        if model:
            cmd += ["--model", model]
        t0 = time.time()
        p = subprocess.run(cmd, cwd=wd, env=env, capture_output=True, text=True, timeout=900)
        wall = round(time.time() - t0, 1)
    tools, nudges, final = [], 0, ""
    for line in p.stdout.splitlines():
        try:
            ev = json.loads(line)
        except ValueError:
            continue
        if ev.get("type") == "assistant":
            for c in ev.get("message", {}).get("content", []):
                if c.get("type") == "tool_use":
                    tools.append({"name": c.get("name"), "kind": classify(c.get("name", ""), c.get("input") or {})})
        if "agent-galaxy: 폰을 한 단계씩" in line:
            nudges += 1
        if ev.get("type") == "result":
            final = ev.get("result", "")
    rec = {"condition": cond, "i": i, "wall_s": wall, "exit": p.returncode,
           "tool_calls": len(tools), "act_calls": sum(t["kind"] == "act" for t in tools),
           "script_calls": sum(t["kind"] == "script" for t in tools), "nudges_seen": nudges,
           "used_script": any(t["kind"] == "script" for t in tools), "final": final[:400], "tools": tools}
    (out_dir / f"{cond}-{i}.json").write_text(json.dumps(rec, ensure_ascii=False, indent=2))
    return rec


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=3)
    ap.add_argument("--out", default="docs/eval-codemode-hook")
    ap.add_argument("--model", default=None)
    a = ap.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    if not ready():
        print(json.dumps({"ok": False, "error": "PHONE_NOT_READY", "hint": "agent-galaxy ready"}))
        return 2
    rows = []
    for i in range(1, a.n + 1):  # interleave conditions so drift hits both
        for cond in ("nohook", "hook"):
            if not ready():
                print(json.dumps({"ok": False, "error": "PHONE_NOT_READY", "at": f"{cond}-{i}"}))
                return 2
            r = one_run(cond, i, out, a.model)
            rows.append(r)
            print(json.dumps({k: r[k] for k in ("condition", "i", "wall_s", "tool_calls", "act_calls", "script_calls", "nudges_seen")}, ensure_ascii=False), flush=True)
    summ = {}
    for cond in ("nohook", "hook"):
        rs = [r for r in rows if r["condition"] == cond]
        med = lambda k: sorted(r[k] for r in rs)[len(rs) // 2]
        summ[cond] = {"n": len(rs), "median_wall_s": med("wall_s"), "median_tool_calls": med("tool_calls"),
                      "median_act_calls": med("act_calls"), "runs_using_script": sum(r["used_script"] for r in rs)}
    (out.parent / f"{out.name}-summary.json").write_text(json.dumps(summ, ensure_ascii=False, indent=2))
    print(json.dumps(summ, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())

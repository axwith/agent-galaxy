#!/usr/bin/env python3
"""PostToolUse hook (Claude Code · Codex): when an agent drives the phone one step at a time, suggest code mode.

Counts consecutive agent-galaxy manipulation calls (MCP act/tap/swipe/type…, or `agent-galaxy tap|swipe|…` in Bash)
per session. On the (threshold+1)-th call in a row without a `script` call it adds one line of context telling the
agent to write the remaining steps as one script. Never blocks; any error -> silent exit 0 (fail-open).
State: one small JSON file (counts only, no tool input) in $AGENT_GALAXY_RUNTIME_DIR or ~/.cache/agent-galaxy.

usage: hook (stdin JSON)  |  codemode_nudge.py --selftest
"""
import json, os, re, sys, tempfile, time
from pathlib import Path

THRESHOLD = int(os.environ.get("AGENT_GALAXY_NUDGE_THRESHOLD", "3") or 3)
MCP_ACT = re.compile(r"^mcp__.*agent[-_]galaxy.*__(android_)?(act|tap|swipe|type|fill|key|scroll|launch|back|home|button|locate)$")
MCP_SCRIPT = re.compile(r"^mcp__.*agent[-_]galaxy.*__(android_)?(script|batch)$")
CLI_ACT = re.compile(r"\bagent-galaxy\b[^|;&\n]*?\s(tap|swipe|type|fill|key|scroll|launch|back|home|button|act)\b")
CLI_SCRIPT = re.compile(r"\bagent-galaxy\b[^|;&\n]*?\s(script|batch)\b")
MESSAGE = (
    "agent-galaxy: 폰을 한 단계씩 {n}번 연달아 조작했습니다. 단계마다 모델이 생각하면 느려집니다. "
    "남은 단계를 JS 워크플로 하나로 짜서 한 번에 실행하세요 — `agent-galaxy --allow-control script --file <경로>` "
    "(MCP `script`). 시작은 `android.ready({throw:true})`, 결과는 `{ok, verified, evidence, steps}`. "
    "비슷한 워크플로가 있으면 레퍼런스로: `agent-galaxy script --list` → `--show <이름>`으로 꺼내 고쳐 쓰고, `--save <이름>`을 붙여 돌리면 verified:true일 때 보관함에 저장된다. 절차는 agent-galaxy 스킬 references/flow.md."
)


def state_path() -> Path:
    base = os.environ.get("AGENT_GALAXY_RUNTIME_DIR") or str(Path.home() / ".cache" / "agent-galaxy")
    return Path(base) / "codemode-nudge.json"


def classify(tool_name: str, tool_input: dict) -> str:
    """'act' | 'script' | 'other'"""
    if MCP_SCRIPT.search(tool_name or ""):
        return "script"
    if MCP_ACT.search(tool_name or ""):
        return "act"
    if tool_name in ("Bash", "shell", "exec_command", "local_shell"):
        cmd = tool_input.get("command") or tool_input.get("cmd") or ""
        if isinstance(cmd, list):
            cmd = " ".join(map(str, cmd))
        if CLI_SCRIPT.search(cmd):
            return "script"
        if CLI_ACT.search(cmd):
            return "act"
    return "other"


def step(event: dict, path: Path) -> str | None:
    kind = classify(event.get("tool_name", ""), event.get("tool_input") or {})
    if kind == "other":
        return None
    sid = str(event.get("session_id") or "default")
    try:
        st = json.loads(path.read_text())
    except Exception:
        st = {}
    s = st.get(sid, {"n": 0, "nudged": False})
    if kind == "script":
        s = {"n": 0, "nudged": False}
        out = None
    else:
        s["n"] += 1
        out = None
        if s["n"] > THRESHOLD and not s["nudged"]:
            s["nudged"] = True
            out = MESSAGE.replace("{n}", str(s["n"]))
    s["t"] = int(time.time())
    st[sid] = s
    # keep the file small: drop sessions idle for a day
    st = {k: v for k, v in st.items() if int(time.time()) - int(v.get("t", 0)) < 86400}
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(st))
    return out


def emit(event: dict, text: str) -> None:
    name = event.get("hook_event_name") or "PostToolUse"
    print(json.dumps({"hookSpecificOutput": {"hookEventName": name, "additionalContext": text}}, ensure_ascii=False))


def selftest() -> int:
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "s.json"
        act = {"session_id": "s1", "tool_name": "mcp__agent-galaxy__android_act", "tool_input": {"action": "tap"}}
        bash_act = {"session_id": "s1", "tool_name": "Bash", "tool_input": {"command": "agent-galaxy --allow-control tap 540 1200"}}
        script = {"session_id": "s1", "tool_name": "Bash", "tool_input": {"command": "agent-galaxy --allow-control script --file wf.js"}}
        other = {"session_id": "s1", "tool_name": "Read", "tool_input": {"file_path": "x"}}
        got = [step(act, p), step(bash_act, p), step(other, p), step(act, p)]
        assert got[:3] == [None, None, None] and got[3] is None, got  # 3 manipulations so far
        fourth = step(act, p)
        assert fourth and "script" in fourth and "4번" in fourth, fourth
        assert step(act, p) is None, "nudges once per streak"
        assert step(script, p) is None
        assert [step(act, p) for _ in range(3)] == [None] * 3, "counter reset after script"
        assert step(bash_act, p), "nudges again after a new streak"
        assert step({"session_id": "s2", "tool_name": "Bash", "tool_input": {"command": "ls"}}, p) is None
        assert classify("mcp__plugin_agent-galaxy_agent-galaxy__android_script", {}) == "script"
        assert classify("Bash", {"command": "agent-galaxy status"}) == "other"
    print("selftest ok")
    return 0


def main() -> int:
    if "--selftest" in sys.argv:
        return selftest()
    try:
        event = json.load(sys.stdin)
        text = step(event, state_path())
        if text:
            emit(event, text)
    except Exception:
        pass  # fail-open: never break the agent's tool call
    return 0


if __name__ == "__main__":
    sys.exit(main())

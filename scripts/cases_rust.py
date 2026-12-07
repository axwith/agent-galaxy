"""10 real-device capability cases + UI-Venus grounding eval, driven through the Rust `agent-galaxy` CLI.

Usage: python3 scripts/cases_rust.py <binary> <out.json> [--only C01,C02] [--skip-grounding]
Env: AGENT_GALAXY_TEST_URL=http://<mac-lan-ip>:8765/canvas.html (serve artifacts/web). Harmless actions only.
"""
from __future__ import annotations

import json
import os
import re
import statistics
import subprocess
import sys
import time
import traceback

BIN = sys.argv[1]
OUT = sys.argv[2]
ONLY = set(sys.argv[sys.argv.index("--only") + 1].split(",")) if "--only" in sys.argv else set()
TEST_URL = os.environ.get("AGENT_GALAXY_TEST_URL", "http://127.0.0.1:8765/canvas.html")


def cli(*args: str, control: bool = False, check: bool = True) -> dict:
    cmd = [BIN] + (["--allow-control"] if control else []) + list(args)
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
    try:
        d = json.loads(p.stdout or p.stderr)
    except json.JSONDecodeError:
        raise AssertionError(f"non-JSON from {args}: {(p.stdout or p.stderr)[:200]}")
    if check and d.get("ok") is False:
        raise AssertionError(f"{args[0]} failed: {d.get('error')} {d.get('message', '')[:160]}")
    return d


_SERIAL: list[str] = []


def adb(*args: str) -> str:
    if not _SERIAL:
        _SERIAL.append(cli("status")["serial"])
    return subprocess.run(["adb", "-s", _SERIAL[0], "shell", *args], capture_output=True, text=True, timeout=30).stdout


def els() -> list[dict]:
    # Full tree: --interactive drops non-clickable nodes such as the already-selected tab.
    return cli("read")["elements"]


def wait_for(pattern: str, timeout: float = 6.0, interval: float = 0.3) -> dict:
    """Poll the tree until `pattern` shows up (replaces fixed sleeps)."""
    end = time.time() + timeout
    while True:
        e = find(els(), pattern)
        if e or time.time() > end:
            if not e:
                raise AssertionError(f"timed out waiting for {pattern!r}")
            return e
        time.sleep(interval)


def wait_any(patterns: list[str], timeout: float = 6.0) -> list[str]:
    end = time.time() + timeout
    while True:
        ls = labels(els())
        if any(re.search(p, l) for p in patterns for l in ls) or time.time() > end:
            return ls
        time.sleep(0.3)


def labels(es: list[dict]) -> list[str]:
    return [e.get("label", "") for e in es]


def find(es: list[dict], pattern: str) -> dict | None:
    rx = re.compile(pattern)
    # Largest match = the tappable row/tab container rather than its inner text node.
    hits = [e for e in es if rx.search(e.get("label", "") or "")]
    return max(hits, key=lambda e: e["bounds"]["width"] * e["bounds"]["height"]) if hits else None


def center(e: dict) -> tuple[str, str]:
    b = e["bounds"]
    return str(b["x"] + b["width"] // 2), str(b["y"] + b["height"] // 2)


def tap(e: dict) -> None:
    cli("tap", *center(e), control=True)


def home() -> None:
    # Twice: the first Home can be eaten by an open keyboard/search overlay.
    cli("home", control=True)
    time.sleep(0.4)
    cli("home", control=True)
    wait_for(r"^Play 스토어$|^전화$", timeout=4)


def settings_root() -> None:
    home()
    cli("terminate", "com.android.settings.intelligence", control=True, check=False)
    adb("am", "start", "-W", "--activity-clear-task", "-a", "android.settings.SETTINGS")
    wait_for(r"^설정 검색$")
    later = find(els(), r"^나중에$")
    if later:
        tap(later)
        time.sleep(0.5)


def fresh(pkg: str, ready: str = r".") -> None:
    home()
    cli("terminate", pkg, control=True, check=False)
    cli("launch", pkg, control=True)
    wait_for(ready, timeout=8)


def scroll_to(pattern: str, direction: str = "down", tries: int = 7) -> dict:
    for _ in range(tries):
        e = find(els(), pattern)
        if e:
            return e
        cli("scroll", direction, control=True)
        time.sleep(0.25)
    raise AssertionError(f"not found after scrolling: {pattern!r}")


# ---------------------------------------------------------------- cases
def c01() -> dict:
    """설정 → 배터리 화면 진입 후 잔량(%) 읽기"""
    settings_root()
    tap(scroll_to(r"^배터리$"))
    ls = wait_any([r"\d{1,3}\s*%"])
    m = re.search(r"(\d{1,3})\s*%", " ".join(l for l in ls if "퍼센트" not in l))
    assert m, ls[:12]
    return {"battery_percent": int(m.group(1))}


def c02() -> dict:
    """설정 검색에 한글 '밝기' 입력 → 결과에 밝기 항목"""
    settings_root()
    tap(wait_for(r"^설정 검색$"))
    r = cli("type", "밝기", control=True)
    ls = wait_any([r"밝기 최적화|화면 밝기"])
    hits = [l for l in ls if "밝기" in l]
    assert len(hits) >= 2, hits
    return {"method": r.get("method"), "results": hits[:4]}


def c03() -> dict:
    """스크롤로 휴대전화 정보 → 소프트웨어 정보 → Android 버전 읽기"""
    settings_root()
    tap(scroll_to(r"^휴대전화 정보"))
    wait_for(r"^소프트웨어 정보|^상태 정보|^법률 정보")
    tap(scroll_to(r"^소프트웨어 정보"))
    wait_for(r"^Android 버전")
    ls = [l for l in labels(els()) if l.strip()]
    i = next(k for k, l in enumerate(ls) if l.startswith("Android 버전"))
    m = re.search(r"\b(\d{2})\b", ls[i] + " " + " ".join(ls[i + 1:i + 3]))
    assert m, ls[i:i + 3]
    return {"android": m.group(1)}


def c04() -> dict:
    """시계 → 스톱워치 → 시작, 3초 뒤 중지 → 경과 시간 → 초기화 (시작 버튼은 트리에 없어 UI-Venus)"""
    fresh("com.sec.android.app.clockpackage", ready=r"^스톱워치$")
    tap(wait_for(r"^스톱워치$"))
    time.sleep(0.4)
    reset = find(els(), r"^초기화$")
    if reset:
        tap(reset)
    start = find(els(), r"^시작$")
    if start:
        x, y = center(start)
    else:
        loc = cli("locate", "시작 버튼")
        x, y = str(loc["x"]), str(loc["y"])
    cli("tap", x, y, control=True)
    time.sleep(3.0)
    cli("tap", x, y, control=True)
    ls = wait_any([r"\d+(?:\.\d+)?초"])
    m = re.search(r"(\d+(?:\.\d+)?)초", " ".join(ls))
    assert m, ls[:10]
    reset = find(els(), r"^초기화$")
    if reset:
        tap(reset)
    secs = float(m.group(1))
    assert 2.5 <= secs <= 8.0, secs
    return {"elapsed_s": secs}


def _chrome_go(text: str, expect: str) -> list[str]:
    fresh("com.android.chrome", ready=r".")
    end = time.time() + 6
    bar = None
    while bar is None and time.time() < end:
        bar = next((e for e in els() if (e.get("resource_id") or "").endswith(("url_bar", "search_box_text"))), None)
    assert bar, "no address bar"
    tap(bar)
    cli("type", text, control=True)
    cli("key", "enter", control=True)
    return wait_any([expect], timeout=10)


def c05() -> dict:
    """Chrome 주소창에 example.com → 페이지 확인"""
    ls = _chrome_go("example.com", r"(?i)domain")
    assert any("domain" in l.lower() for l in ls), ls[:12]
    return {"ok": True}


def c06() -> dict:
    """Chrome 한글 검색 → 결과에 검색어"""
    ls = _chrome_go("안드로이드 접근성 서비스", r"접근성")
    assert any("접근성" in l for l in ls), ls[:12]
    return {"ok": True}


def c07() -> dict:
    """Play 스토어 한글 '계산기' 검색 (설치 안 함)"""
    fresh("com.android.vending", ready=r"^검색$")
    tap(wait_for(r"^검색$"))
    tap(wait_for(r"앱 및 게임 검색"))
    cli("type", "계산기", control=True)
    cli("key", "enter", control=True)
    ls = wait_any([r"삼성 계산기|계산기\n"], timeout=10)
    hits = [l for l in ls if "계산기" in l]
    assert len(hits) >= 2, hits
    return {"hits": [h[:30] for h in hits[:3]]}


def c08() -> dict:
    """홈 화면 Play 스토어 아이콘 길게 누르기 → 메뉴 → 닫기"""
    home()
    icon = wait_for(r"^Play 스토어$")
    cli("tap", *center(icon), "--long", control=True)
    ls = wait_any([r"앱 정보|홈에서 삭제|위젯"])
    menu = [l for l in ls if re.search(r"앱 정보|선택|삭제|위젯", l)]
    cli("back", control=True)
    assert menu, "no long-press menu"
    return {"menu": menu[:4]}


def c09() -> dict:
    """사람 개입: pause 중 탭 거부 → resume 후 탭"""
    home()
    icon = wait_for(r"^Play 스토어$")
    cli("pause", "--reason", "case09")
    blocked = cli("tap", *center(icon), control=True, check=False)
    cli("resume")
    assert blocked.get("error") == "PAUSED_BY_HUMAN", blocked
    cli("tap", *center(icon), control=True)
    end = time.time() + 5
    fg = ""
    while time.time() < end and fg != "com.android.vending":
        fg = cli("status")["foreground_package"]
    return {"blocked": blocked["error"], "after_resume_fg": fg}


def c10() -> dict:
    """캔버스 버튼(트리에 없음)을 tap --find로 탭 + '결제하기 버튼'은 차단"""
    adb("am", "start", "-W", "-a", "android.intent.action.VIEW", "-d", f"{TEST_URL}?t={int(time.time())}", "com.android.chrome")
    wait_for(r"canvas\.html", timeout=8)
    time.sleep(0.8)  # let the canvas paint
    assert not find(els(), r"^확인$"), "확인 unexpectedly in tree"
    r = cli("tap", "--find", "파란색 확인 버튼", control=True)
    url = wait_for(r"clicked-", timeout=4).get("label", "")
    gate = cli("tap", "--find", "결제하기 버튼", control=True, check=False)
    assert gate.get("error") == "APPROVAL_REQUIRED", gate
    return {"url": url[:60], "ground_ms": r.get("grounding", {}).get("ms"), "gate": gate["error"]}


CASES = [("C01", c01), ("C02", c02), ("C03", c03), ("C04", c04), ("C05", c05),
         ("C06", c06), ("C07", c07), ("C08", c08), ("C09", c09), ("C10", c10)]

GROUND = [
    (settings_root, "설정 검색 버튼", r"^설정 검색$"),
    (settings_root, "search icon at the top", r"^설정 검색$"),
    (settings_root, "연결", r"^연결 "),
    (settings_root, "Wi-Fi와 블루투스 설정", r"^연결 "),
    (settings_root, "소리 및 진동", r"^소리 및 진동"),
    (settings_root, "알림 설정", r"^알림 "),
    (lambda: fresh("com.sec.android.app.clockpackage"), "스톱워치 탭", r"^스톱워치$"),
    (None, "타이머 탭", r"^타이머$"),
    (None, "알람 탭", r"^알람$"),
    (None, "세계시각", r"^세계시각$"),
    (home, "전화 앱", r"^전화$"),
    (None, "메시지 앱", r"^메시지$"),
    (None, "카메라 앱", r"^카메라$"),
    (lambda: fresh("com.android.vending", ready=r"^검색$"), "하단의 검색 탭", r"^검색$"),
    (None, "게임 탭", r"^게임$"),
]


def gt_box(es: list[dict], pattern: str) -> dict | None:
    """Ground truth = smallest clickable element containing the labeled node (row/tab, not just its text)."""
    rx = re.compile(pattern)
    lab = next((e for e in es if rx.search(e.get("label", "") or "")), None)
    if lab is None:
        return None
    cx, cy = (int(v) for v in center(lab))
    boxes = [e for e in es if e.get("clickable") and e["bounds"]["x"] <= cx <= e["bounds"]["x"] + e["bounds"]["width"]
             and e["bounds"]["y"] <= cy <= e["bounds"]["y"] + e["bounds"]["height"] and e["bounds"]["height"] < 600]
    return min(boxes, key=lambda e: e["bounds"]["width"] * e["bounds"]["height"]) if boxes else lab


def grounding_eval() -> dict:
    rows, es = [], []
    for setup, instruction, gt in GROUND:
        if setup:
            setup()
            es = cli("read")["elements"]
        target = gt_box(es, gt)
        if not target:
            rows.append({"instruction": instruction, "skip": gt})
            continue
        d = cli("locate", instruction)
        b = target["bounds"]
        ok = b["x"] <= d["x"] <= b["x"] + b["width"] and b["y"] <= d["y"] <= b["y"] + b["height"]
        rows.append({"instruction": instruction, "ok": ok, "pred": [d["x"], d["y"]], "ms": d["ms"]})
        print("  ground", rows[-1], flush=True)
    done = [r for r in rows if "ok" in r]
    return {"n": len(done), "hit": sum(r["ok"] for r in done),
            "median_ms": statistics.median([r["ms"] for r in done]) if done else None, "rows": rows}


if __name__ == "__main__":
    # Warm daemon: reuses the helper session across CLI calls (read ~0.4 s instead of ~2 s).
    if not cli("daemon", "status", check=False).get("running"):
        subprocess.Popen([BIN, "--allow-control", "daemon", "start"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1.5)
    t_all = time.time()
    results = []
    for cid, fn in CASES:
        if ONLY and cid not in ONLY:
            continue
        t0 = time.time()
        try:
            r = {"id": cid, "title": fn.__doc__, "pass": True, "detail": fn()}
        except Exception as exc:
            r = {"id": cid, "title": fn.__doc__, "pass": False, "error": f"{type(exc).__name__}: {exc}",
                 "trace": traceback.format_exc()[-400:]}
        r["seconds"] = round(time.time() - t0, 1)
        results.append(r)
        print(json.dumps({k: v for k, v in r.items() if k != "trace"}, ensure_ascii=False)[:300], flush=True)
        try:
            home()
        except Exception:
            pass
    summary = {"cases_pass": sum(r["pass"] for r in results), "cases_total": len(results)}
    if "--skip-grounding" not in sys.argv:
        summary["grounding"] = grounding_eval()
        home()
    summary["total_seconds"] = round(time.time() - t_all, 1)
    json.dump({"summary": summary, "cases": results}, open(OUT, "w"), ensure_ascii=False, indent=1)
    print("SUMMARY", json.dumps({k: (v if k != "grounding" else {kk: vv for kk, vv in v.items() if kk != "rows"}) for k, v in summary.items()}, ensure_ascii=False))

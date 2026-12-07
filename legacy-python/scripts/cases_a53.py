"""10 real-device capability cases for agent-galaxy. Each case acts, then verifies from a fresh observation.

Usage: python scripts/cases_a53.py <out.json> [case_id ...]
Only harmless actions: no messages, calls, payments, deletions or settings changes.
"""
from __future__ import annotations

import json
import os
import re
import sys
import time
import traceback
from typing import Any, Callable, Optional

from agent_galaxy.policy import ControlPolicyError
from agent_galaxy.service import AndroidSession

S = AndroidSession(allow_control=True)
S.policy.min_action_interval_ms = 0
# Serve artifacts/web from the Mac (python3 -m http.server 8765 --bind 0.0.0.0) and point this at its LAN IP.
MAC_URL = os.environ.get("AGENT_GALAXY_TEST_URL", "http://127.0.0.1:8765/canvas.html")


def obs(mode: str = "auto", som: bool = False) -> dict:
    time.sleep(0.6)
    S.wait_stable(timeout_s=4.0)
    return S.observe(mode=mode, som=som)


def labels(o: dict) -> list[str]:
    return [e["label"] for e in o["elements"]]


def text_of(o: dict) -> str:
    return "\n".join(labels(o))


def find(o: dict, pattern: str, *, role: Optional[str] = None) -> Optional[dict]:
    rx = re.compile(pattern)
    for e in o["elements"]:
        if rx.search(e["label"]) and (role is None or e["role"] == role):
            return e
    return None


def find_scrolling(pattern: str, *, direction: str = "up", max_swipes: int = 6, mode: str = "tree", role=None) -> tuple[dict, dict]:
    o = obs(mode)
    for _ in range(max_swipes + 1):
        e = find(o, pattern, role=role)
        if e:
            return o, e
        S.swipe(direction, duration_ms=450)
        o = obs(mode)
    raise AssertionError(f"not found after scrolling: {pattern!r}; last labels={labels(o)[:15]}")


def tap(e: dict) -> None:
    S.tap(e["ref"])


def home() -> None:
    S.press_key("home")
    time.sleep(1.0)


def fresh(pkg: str) -> None:
    home()
    S.stop(pkg)
    if pkg == "com.android.settings":
        S.stop("com.android.settings.intelligence")  # settings search lives in its own package
    time.sleep(0.5)
    if pkg == "com.android.settings":
        # One UI restores the last sub-page even after force-stop; clear the task to land on the root list.
        S.dev.shell("am start -W --activity-clear-task -a android.settings.SETTINGS")
    else:
        S.launch(pkg)
    time.sleep(2.5)
    o = obs("tree")
    later = find(o, r"^나중에$")  # One UI software-update reminder sheet: dismiss without updating
    if later:
        tap(later)
        time.sleep(1.0)


# ---------------------------------------------------------------- cases
def c01_battery() -> dict:
    """설정 → 배터리 화면 진입 후 잔량(%) 읽기"""
    fresh("com.android.settings")
    o, e = find_scrolling(r"^배터리", direction="up")
    tap(e)
    o = obs("auto")
    m = re.search(r"(\d{1,3})\s*%", text_of(o))
    assert m, f"no % on battery screen: {labels(o)[:12]}"
    return {"battery_percent": int(m.group(1)), "screen": o["screenshot_path"]}


def c02_settings_search_korean() -> dict:
    """설정 검색에 한글 '밝기' 입력 → 결과에 밝기 항목"""
    fresh("com.android.settings")
    o = obs("tree")
    e = find(o, r"설정 검색|검색")
    assert e, labels(o)
    tap(e)
    time.sleep(1.2)
    S.type_text("밝기")
    time.sleep(1.5)
    o = obs("auto")
    hits = [l for l in labels(o) if "밝기" in l]
    assert len(hits) >= 2, f"search results missing 밝기: {labels(o)[:15]}"
    return {"results": hits[:5], "screen": o["screenshot_path"]}


def c03_android_version() -> dict:
    """스크롤로 휴대전화 정보 → 소프트웨어 정보 → One UI·Android 버전 읽기"""
    fresh("com.android.settings")
    o, e = find_scrolling(r"^휴대전화 정보", direction="up")
    tap(e)
    o, e = find_scrolling(r"^소프트웨어 정보", direction="up")
    tap(e)
    o = obs("tree")
    t = text_of(o)
    oneui = re.search(r"One UI[^\n]*?\n?\s*([\d.]+)", t)
    android = re.search(r"Android 버전\s*\n?\s*(\d+)", t)
    assert android, f"Android version not read: {labels(o)[:15]}"
    return {"android": android.group(1), "one_ui": oneui.group(1) if oneui else None, "screen": o["screenshot_path"]}


def c04_stopwatch() -> dict:
    """시계 → 스톱워치 탭 → 시작, 3초 뒤 중지 → 경과 시간 읽기 → 초기화"""
    fresh("com.sec.android.app.clockpackage")
    o = obs("tree")
    e = find(o, r"스톱워치")
    assert e, labels(o)
    tap(e)
    o = obs("tree")
    leftover = find(o, r"^초기화$")  # a previous run left it paused: reset first
    if leftover:
        tap(leftover)
        o = obs("tree")
    start = find(o, r"^시작$")
    assert start, labels(o)
    tap(start)
    time.sleep(3.0)
    S.tap(f"{start['center']['x']},{start['center']['y']}")  # same button toggles to 중지
    o = obs("auto")
    t = text_of(o)
    m = re.search(r"(\d+(?:\.\d+)?)초", t) or re.search(r"(\d{2}):(\d{2})[.:](\d{2})", t)
    assert m, f"elapsed time not read: {labels(o)[:12]}"
    secs = float(m.group(1)) if m.lastindex == 1 else int(m.group(1)) * 60 + int(m.group(2)) + int(m.group(3)) / 100
    reset = find(o, r"초기화")
    if reset:
        tap(reset)
    assert 2.5 <= secs <= 8.0, f"elapsed {secs}s out of range"
    return {"elapsed_s": secs, "reset": bool(reset), "screen": o["screenshot_path"]}


def _chrome_go(text: str) -> dict:
    fresh("com.android.chrome")
    o = obs("tree")
    bar = next((e for e in o["elements"] if (e.get("identifier") or "").endswith(("url_bar", "search_box_text"))), None)
    assert bar, f"no address bar: {labels(o)[:12]}"
    tap(bar)
    time.sleep(1.0)
    S.type_text(text)
    time.sleep(0.5)
    S.press_key("enter")
    time.sleep(4.0)
    return obs("auto")


def c05_chrome_url() -> dict:
    """Chrome 주소창에 example.com 입력 → 페이지 제목 확인"""
    o = _chrome_go("example.com")
    t = text_of(o)
    assert "This domain is for use" in t or "Example Domain" in t, labels(o)[:15]
    return {"found": [l for l in labels(o) if "domain" in l.lower()][:2], "screen": o["screenshot_path"]}


def c06_chrome_korean_search() -> dict:
    """Chrome 주소창에 한글 검색어 → 검색 결과에 검색어 표시"""
    q = "안드로이드 접근성 서비스"
    o = _chrome_go(q)
    t = text_of(o)
    assert "접근성" in t, labels(o)[:15]
    return {"query": q, "hits": [l for l in labels(o) if "접근성" in l][:4], "screen": o["screenshot_path"]}


def c07_playstore_search() -> dict:
    """Play 스토어 검색에 한글 '계산기' 입력 → 결과 목록 (설치는 하지 않음)"""
    fresh("com.android.vending")
    o = obs("tree")
    tab = find(o, r"^검색$")
    assert tab, labels(o)[:15]
    tap(tab)
    o = obs("tree")
    e = find(o, r"앱 및 게임 검색")
    assert e, labels(o)[:15]
    tap(e)
    time.sleep(1.2)
    S.type_text("계산기")
    time.sleep(0.5)
    S.press_key("enter")
    time.sleep(4.0)
    o = obs("auto")
    hits = [l for l in labels(o) if "계산기" in l]
    assert len(hits) >= 2, labels(o)[:15]
    return {"hits": hits[:5], "screen": o["screenshot_path"]}


def c08_long_press_menu() -> dict:
    """홈 화면 Play 스토어 아이콘 길게 누르기 → 바로가기 메뉴 표시 → 뒤로 닫기"""
    home()
    o = obs("tree")
    icon = find(o, r"^Play 스토어$")
    assert icon, labels(o)[:20]
    S.tap(icon["ref"], long=True)
    time.sleep(1.2)
    o = obs("tree")
    menu = [l for l in labels(o) if re.search(r"앱 정보|선택|삭제|위젯|설치|라이브러리|검색|일시정지", l)]
    S.press_key("back")
    assert menu, f"no long-press menu: {labels(o)[:15]}"
    return {"menu_items": menu[:6], "screen": o["screenshot_path"]}


def c09_human_takeover() -> dict:
    """사람 개입: pause 중 탭 거부 → resume 후 탭 성공"""
    home()
    o = obs("tree")
    target = find(o, r"^Play 스토어$")
    assert target, labels(o)[:20]
    S.policy.set_paused(True, "case09")
    blocked = None
    try:
        S.tap(target["ref"])
    except ControlPolicyError as exc:
        blocked = exc.code
    finally:
        S.policy.set_paused(False)
    assert blocked == "PAUSED_BY_HUMAN", blocked
    S.tap(target["ref"])
    time.sleep(2.0)
    fg = S.dev.foreground_package()
    home()
    return {"blocked_code": blocked, "after_resume_fg": fg}


def c10_canvas_vision_and_risk_gate() -> dict:
    """맥이 띄운 캔버스 페이지: 트리에 없는 '확인' 버튼을 UI-Venus로 찾아 탭, '결제하기'는 게이트가 차단"""
    S.dev.shell(f"am start -a android.intent.action.VIEW -d {MAC_URL}?t={int(time.time())} com.android.chrome")
    time.sleep(5.0)
    o = obs("tree", som=True)
    assert not find(o, r"^확인$"), "확인 unexpectedly in the tree"
    res = S.tap_find("파란색 확인 버튼")
    time.sleep(1.5)
    o2 = obs("tree")
    url = next((e["label"] for e in o2["elements"] if (e.get("identifier") or "").endswith("url_bar")), "")
    clicked = "clicked-" in url and ("확인" in url or "%ED%99%95%EC%9D%B8" in url)
    gate = None
    try:
        S.tap_find("결제하기 버튼")
    except ControlPolicyError as exc:
        gate = exc.code
    assert clicked, f"canvas click not registered: url={url!r} tap={res}"
    assert gate == "APPROVAL_REQUIRED", gate
    return {"venus_tap": res, "url": url, "risk_gate": gate, "screen": o["som_path"]}


CASES: list[tuple[str, Callable[[], dict]]] = [
    ("C01", c01_battery), ("C02", c02_settings_search_korean), ("C03", c03_android_version),
    ("C04", c04_stopwatch), ("C05", c05_chrome_url), ("C06", c06_chrome_korean_search),
    ("C07", c07_playstore_search), ("C08", c08_long_press_menu), ("C09", c09_human_takeover),
    ("C10", c10_canvas_vision_and_risk_gate),
]

if __name__ == "__main__":
    out = sys.argv[1]
    only = set(sys.argv[2:])
    results: list[dict[str, Any]] = []
    for cid, fn in CASES:
        if only and cid not in only:
            continue
        t0 = time.time()
        try:
            detail = fn()
            r = {"id": cid, "title": fn.__doc__, "pass": True, "detail": detail}
        except Exception as exc:
            r = {"id": cid, "title": fn.__doc__, "pass": False, "error": f"{type(exc).__name__}: {exc}",
                 "trace": traceback.format_exc()[-600:]}
        r["seconds"] = round(time.time() - t0, 1)
        results.append(r)
        print(json.dumps({k: v for k, v in r.items() if k != "trace"}, ensure_ascii=False)[:500], flush=True)
        try:
            home()
        except Exception:
            pass
    json.dump(results, open(out, "w"), ensure_ascii=False, indent=1)
    print(f"PASS {sum(r['pass'] for r in results)}/{len(results)}")

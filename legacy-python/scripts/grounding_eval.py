"""UI-Venus grounding accuracy on the real phone.

Ground truth = accessibility-tree element bounds for a known label; success = predicted point inside the box.
Each item: (screen setup, instruction given to the model, regex selecting the ground-truth tree element).
Usage: python scripts/grounding_eval.py <out.json>
"""
from __future__ import annotations

import json
import re
import statistics
import sys
import time

from agent_galaxy.service import AndroidSession

S = AndroidSession(allow_control=True)
S.policy.min_action_interval_ms = 0


def settings_root():
    S.press_key("home")
    S.stop("com.android.settings")
    S.stop("com.android.settings.intelligence")
    S.dev.shell("am start -W --activity-clear-task -a android.settings.SETTINGS")
    time.sleep(2.5)


def clock_stopwatch():
    S.press_key("home")
    S.stop("com.sec.android.app.clockpackage")
    S.launch("com.sec.android.app.clockpackage")
    time.sleep(2.5)


def home():
    S.press_key("home")
    time.sleep(1.5)


def playstore():
    S.press_key("home")
    S.stop("com.android.vending")
    S.launch("com.android.vending")
    time.sleep(4.0)


ITEMS = [
    (settings_root, "설정 검색 버튼", r"^설정 검색$"),
    (settings_root, "search icon at the top", r"^설정 검색$"),
    (settings_root, "연결", r"^연결 "),
    (settings_root, "Wi-Fi와 블루투스 설정", r"^연결 "),
    (settings_root, "소리 및 진동", r"^소리 및 진동"),
    (settings_root, "알림 설정", r"^알림 "),
    (settings_root, "화면 밝기나 다크 모드를 바꾸는 메뉴", r"^디스플레이"),
    (clock_stopwatch, "스톱워치 탭", r"^스톱워치$"),
    (clock_stopwatch, "타이머 탭", r"^타이머$"),
    (clock_stopwatch, "알람 탭", r"^알람$"),
    (clock_stopwatch, "세계시각", r"^세계시각$"),
    (clock_stopwatch, "더보기 메뉴(점 세 개)", r"^옵션 더보기$"),
    (home, "Play 스토어 앱 아이콘", r"^Play 스토어$"),
    (home, "전화 앱", r"^전화$"),
    (home, "메시지 앱", r"^메시지$"),
    (home, "카메라 앱", r"^카메라$"),
    (home, "갤러리", r"^갤러리$"),
    (playstore, "하단의 검색 탭", r"^검색$"),
    (playstore, "게임 탭", r"^게임$"),
    (playstore, "앱 탭", r"^앱$"),
]

rows = []
last_setup = None
for setup, instruction, gt in ITEMS:
    if setup is not last_setup:
        setup()
        obs = S.observe(mode="tree")
        last_setup = setup
    target = next((e for e in obs["elements"] if re.search(gt, e["label"])), None)
    if target is None:
        rows.append({"instruction": instruction, "skip": f"ground truth {gt!r} not on screen"})
        print(rows[-1], flush=True)
        continue
    loc = S.locate(instruction)
    b = target["bounds"]
    ok = bool(loc["ok"]) and b["x"] <= loc["x"] <= b["x"] + b["width"] and b["y"] <= loc["y"] <= b["y"] + b["height"]
    rows.append({"instruction": instruction, "gt": target["label"][:30], "ok": ok, "pred": [loc.get("x"), loc.get("y")],
                 "box": b, "ms": loc.get("ms")})
    print({k: rows[-1][k] for k in ("instruction", "gt", "ok", "pred", "ms")}, flush=True)

done = [r for r in rows if "ok" in r]
acc = sum(r["ok"] for r in done) / max(1, len(done))
ms = [r["ms"] for r in done[1:]] or [0]  # first call includes model load
summary = {"n": len(done), "skipped": len(rows) - len(done), "accuracy": round(acc, 3),
           "median_ms_warm": round(statistics.median(ms)), "first_call_ms": done[0]["ms"] if done else None}
json.dump({"summary": summary, "rows": rows}, open(sys.argv[1], "w"), ensure_ascii=False, indent=1)
print("SUMMARY", summary)
S.press_key("home")

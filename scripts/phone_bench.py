"""Galaxy A53 latency bench for agent-galaxy (wall clock per command, CLI process start included).

phase readonly: capture / tree / observe / adb round-trip / uiautomator dump / input overhead (no-op key 0).
phase control:  Settings home -> "디스플레이" screen by four routes, each followed by Back:
  model  = tap --find (screenshot + UI-Venus + AX) then wait --text
  select = tap 'text="디스플레이"' (AX tree, no model) then wait --text
  intent = am start -a android.settings.DISPLAY_SETTINGS then wait --text
  input  = raw `adb shell input tap X Y` at the element centre (coordinates cached from a prior run) then wait --text
Usage: python3 scripts/phone_bench.py readonly|control [N]  (raw JSON goes next to this file; copy to docs/bench-speed/)
"""
import json, statistics, subprocess, sys, time
from pathlib import Path

AG = "agent-galaxy"
N = int(sys.argv[2]) if len(sys.argv) > 2 else 5
OUT = Path(__file__).with_name(f"phone_{sys.argv[1]}.json")


def run(cmd, check=True):
    t = time.perf_counter()
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
    dt = time.perf_counter() - t
    if check and p.returncode not in (0,):
        raise RuntimeError(f"{cmd} -> {p.returncode}: {p.stdout[-300:]} {p.stderr[-300:]}")
    return dt, p.stdout


def bench(name, cmd, n=N, check=True):
    ts = []
    for _ in range(n):
        dt, _ = run(cmd, check)
        ts.append(dt)
    r = {"median_s": round(statistics.median(ts), 3), "min_s": round(min(ts), 3), "max_s": round(max(ts), 3), "n": n}
    print(f"{name:28s} {r}", flush=True)
    return r


res = {}
if sys.argv[1] == "readonly":
    res["adb_shell_true"] = bench("adb shell true", ["adb", "shell", "true"])
    res["adb_screencap_j"] = bench("adb screencap -j", ["sh", "-c", "adb exec-out screencap -j > /dev/null"])
    res["adb_screencap_p"] = bench("adb screencap -p", ["sh", "-c", "adb exec-out screencap -p > /dev/null"], n=3)
    res["adb_uiautomator_dump"] = bench("adb uiautomator dump", ["adb", "shell", "uiautomator", "dump", "/dev/tty"], n=3, check=False)
    res["adb_input_keyevent0"] = bench("adb input keyevent 0", ["adb", "shell", "input", "keyevent", "0"])
    for d in ("no_daemon", "daemon"):
        flag = ["--no-daemon"] if d == "no_daemon" else []
        if d == "daemon":
            # `daemon start` stays in the foreground: detach it and wait for the socket.
            subprocess.Popen([AG, "daemon", "start"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                             stdin=subprocess.DEVNULL, start_new_session=True)
            for _ in range(30):
                time.sleep(1)
                if '"running":true' in run([AG, "daemon", "status"], check=False)[1]:
                    break
        res[f"ag_screenshot_{d}"] = bench(f"ag screenshot {d}", [AG, *flag, "screenshot", "-o", str(Path(__file__).with_name("shot.png"))])
        res[f"ag_read_{d}"] = bench(f"ag read {d}", [AG, *flag, "read", "--interactive"])
        res[f"ag_observe_{d}"] = bench(f"ag observe {d}", [AG, *flag, "observe", "-o", str(Path(__file__).with_name("shot.png"))])
        res[f"ag_status_{d}"] = bench(f"ag status {d}", [AG, *flag, "status"])
else:
    C = [AG, "--allow-control"]
    WAIT = [AG, "wait", "--text", "밝기", "--timeout", "10", "--interval", "0.2"]
    BACK = ["adb", "shell", "input", "keyevent", "4"]
    HOME_WAIT = [AG, "wait", "--text", "디스플레이", "--timeout", "10", "--interval", "0.2"]
    run(["adb", "shell", "am", "start", "-a", "android.settings.SETTINGS"])
    # 2026-12-09: a sharing card at the top of Settings home can push "디스플레이" below the fold
    run([*C, "scroll", "down", "--until", 'text="디스플레이"'], check=False)
    run(HOME_WAIT)
    # element centre for the raw-coordinate route (what a replay cache would store)
    _, out = run([AG, "find", 'text="디스플레이"', "--limit", "1"])
    el = json.loads(out)["matches"][0] if "matches" in json.loads(out) else json.loads(out)["elements"][0]
    b = el["bounds"]
    cx, cy = b["x"] + b["width"] // 2, b["y"] + b["height"] // 2
    routes = {
        "model": [[*C, "tap", "--find", "설정 목록의 디스플레이 메뉴"]],
        "select": [[*C, "tap", 'text="디스플레이"']],
        # 0.4.0 tap waits for the changed screen by default; --no-wait isolates that cost
        "model_nowait": [[*C, "tap", "--no-wait", "--find", "설정 목록의 디스플레이 메뉴"]],
        "select_nowait": [[*C, "tap", "--no-wait", 'text="디스플레이"']],
        "intent": [["adb", "shell", "am", "start", "-a", "android.settings.DISPLAY_SETTINGS"]],
        "input": [["adb", "shell", "input", "tap", str(cx), str(cy)]],
    }
    for name, steps in routes.items():
        act_t, wait_t, total = [], [], []
        for _ in range(N):
            t0 = time.perf_counter()
            for s in steps:
                run(s)
            t1 = time.perf_counter()
            run(WAIT)
            t2 = time.perf_counter()
            act_t.append(t1 - t0); wait_t.append(t2 - t1); total.append(t2 - t0)
            run(BACK); run(HOME_WAIT)
            if name == "intent":  # intent opens on top of Settings home; one Back returns there
                pass
        res[name] = {k: round(statistics.median(v), 3) for k, v in (("act_s", act_t), ("wait_s", wait_t), ("total_s", total))}
        print(f"{name:8s} {res[name]}", flush=True)
json.dump(res, open(OUT, "w"), ensure_ascii=False, indent=1)
print("saved", OUT)

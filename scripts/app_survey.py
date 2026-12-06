"""Open each app, wait for the screen to settle, observe tree+vision, and record coverage/timing."""
import json, sys, time
from agent_android.service import AndroidSession

serial, out = (sys.argv[1] or None), sys.argv[2]
apps = sys.argv[3:]
s = AndroidSession(serial, allow_control=True)
rows = []
for pkg in apps:
    try:
        s.launch(pkg)
        time.sleep(3.0)
        s.wait_stable(timeout_s=6.0)
        rec = s.observe(mode="auto", som=True)
        els = rec["elements"]
        rows.append({
            "package": pkg, "fg": rec["foreground_package"], "elements": len(els),
            "by_source": {k: sum(1 for e in els if e["source"] == k) for k in sorted({e["source"] for e in els})},
            "coverage": rec["coverage"], "timings": rec["timings"], "notes": rec["notes"], "som": rec["som_path"],
        })
    except Exception as exc:
        rows.append({"package": pkg, "error": f"{type(exc).__name__}: {exc}"})
    finally:
        try:
            s.press_key("home")
        except Exception:
            pass
        time.sleep(1.0)
    print(json.dumps(rows[-1], ensure_ascii=False))
json.dump(rows, open(out, "w"), ensure_ascii=False, indent=1)

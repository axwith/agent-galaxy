#!/usr/bin/env python3
"""acceptance.json의 passes·evidence만 바꾼다(다른 칸은 건드리지 않음).

usage: python3 PRD/mark_acceptance.py AC-03.1,AC-03.2 pass "run_acceptance 5/5 exit 0"
       python3 PRD/mark_acceptance.py AC-08.1 fail "phone locked"
"""
import json, sys, time
from pathlib import Path

p = Path(__file__).resolve().parent / "acceptance.json"
ids, verdict, note = sys.argv[1].split(","), sys.argv[2], sys.argv[3]
items = json.loads(p.read_text())
stamp = time.strftime("%Y-%m-%dT%H:%M:%S%z")
hit = 0
for it in items:
    if it["id"] in ids:
        it["passes"] = verdict == "pass"
        it["evidence"] = f"{note} @ {stamp}"
        hit += 1
p.write_text("[\n" + ",\n".join("  " + json.dumps(a, ensure_ascii=False) for a in items) + "\n]\n")
print(f"marked {hit}/{len(ids)} {verdict}")

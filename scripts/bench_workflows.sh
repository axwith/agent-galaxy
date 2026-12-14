#!/bin/bash
# 4 workflows x N on the phone with the same grounding setting before/after.
# usage: [ANDROID_SERIAL=<serial>] [AGENT_GALAXY_GROUNDING_MODEL=accurate] scripts/bench_workflows.sh <label> [N]
# writes ${OUT_DIR:-/tmp}/bench-<label>.jsonl and prints per-workflow medians
REPO=$(cd "$(dirname "$0")/.." && pwd)
export AGENT_GALAXY_GROUNDING_MODEL=${AGENT_GALAXY_GROUNDING_MODEL:-accurate}
agent-galaxy grounding stop >/dev/null 2>&1; agent-galaxy daemon stop >/dev/null 2>&1; sleep 1
N=${2:-3}; OUT=${OUT_DIR:-/tmp}/bench-$1.jsonl; : > "$OUT"
for i in $(seq 1 $N); do
  for w in youtube-search stopwatch settings-android-version clock-world-list; do
    a='{}'; [ $w = stopwatch ] && a='{"seconds":3}'; [ $w = youtube-search ] && a='{"query":"Claude Code"}'
    agent-galaxy --allow-control home >/dev/null 2>&1; sleep 0.5
    agent-galaxy --allow-control script --file "$REPO/workflows/$w.js" --args "$a" --timeout 120 2>&1 \
      | python3 -c "import json,sys;raw=sys.stdin.read();d=json.loads(raw[raw.index('{'):]);v=d.get('value') or {};print(json.dumps({'w':'$w','i':$i,'verified':v.get('verified'),'total_s':v.get('total_s'),'steps':v.get('steps'),'err':d.get('message')},ensure_ascii=False))" >> "$OUT"
  done
done
python3 - "$OUT" <<'PY'
import json,sys,statistics as st
rows=[json.loads(l) for l in open(sys.argv[1])]
for w in sorted({r['w'] for r in rows}):
    rs=[r for r in rows if r['w']==w]; ts=[r['total_s'] for r in rs if r['total_s']]
    print(f"{w:26s} verified {sum(1 for r in rs if r['verified'])}/{len(rs)}  median {st.median(ts) if ts else None}s  all {ts}")
PY

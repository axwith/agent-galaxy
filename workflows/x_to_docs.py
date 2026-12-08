#!/usr/bin/env python3
"""X 최신 글 수집(폰) → 구글 문서 저장(맥 gws) → 폰에서 문서 열기. 한 번 실행으로 끝까지 돈다.

usage: python3 workflows/x_to_docs.py "Claude Code" [--limit 10] [--no-open]
"""
import argparse, json, os, subprocess, sys, time
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
AG = os.environ.get("AGENT_GALAXY_BIN", "agent-galaxy")


def run(cmd):
    p = subprocess.run(cmd, capture_output=True, text=True)
    out = p.stdout.strip()
    try:
        return json.loads(out[out.index("{"):])
    except ValueError:
        sys.exit(f"실패: {' '.join(cmd[:3])}\n{out}\n{p.stderr.strip()}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("query")
    ap.add_argument("--limit", type=int, default=10)
    ap.add_argument("--no-open", action="store_true")
    a = ap.parse_args()
    t0 = time.time()

    res = run([AG, "--allow-control", "script", "--code", (HERE / "x-search-latest.js").read_text(),
               "--args", json.dumps({"query": a.query, "limit": a.limit})])
    v = res.get("value") or {}
    if not res.get("ok") or not v.get("posts"):
        sys.exit(f"수집 실패: {res.get('message') or v}")
    posts = v["posts"]
    t_phone = time.time() - t0

    now = datetime.now().strftime("%Y-%m-%d %H:%M")
    title = f"X 최신 글 — {a.query} ({now})"
    doc = run(["gws", "docs", "documents", "create", "--json", json.dumps({"title": title})])
    doc_id = doc["documentId"]
    lines = [title, f"수집: 갤럭시 A53 · agent-galaxy 코드 모드 · {len(posts)}건 · 폰 {t_phone:.1f}초", ""]
    for i, p in enumerate(posts, 1):
        lines += [f"{i}. {p['handle']} · {p['time']}", p["text"].strip(), ""]
    run(["gws", "docs", "+write", "--document", doc_id, "--text", "\n".join(lines)])
    url = f"https://docs.google.com/document/d/{doc_id}/edit"
    t_doc = time.time() - t0

    if not a.no_open:
        run([AG, "--allow-control", "launch", "--uri", url])

    print(json.dumps({"ok": True, "posts": len(posts), "doc": url, "phone_s": round(t_phone, 1),
                      "doc_s": round(t_doc, 1), "total_s": round(time.time() - t0, 1),
                      "phone_steps": v.get("steps")}, ensure_ascii=False))


if __name__ == "__main__":
    main()

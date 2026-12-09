#!/usr/bin/env python3
"""X 최신 탭 글 수집(폰 크롬) → 구글 문서 저장(맥 gws) → 폰에서 문서 열기. 한 번 실행으로 끝까지 돈다.

수집은 폰 크롬의 DevTools 소켓(adb forward localabstract:chrome_devtools_remote)으로 DOM을 직접 읽는다.
크롬은 접근성 서비스가 꺼져 있으면 웹 내용을 접근성 트리에 내보내지 않아(2026-12-08 실측) 트리 수집이 0건이 된다.
화면에서는 실제로 검색 페이지가 열리고 스크롤된다.

usage: python3 workflows/x_to_docs.py "Claude Code" [--limit 10] [--no-open]
"""
import argparse, json, os, subprocess, sys, time, urllib.parse, urllib.request
from datetime import datetime

import websocket  # websocket-client

AG = os.environ.get("AGENT_GALAXY_BIN", "agent-galaxy")
FWD_PORT = 9333

HARVEST_JS = r"""
(() => {
  const out = [];
  for (const a of document.querySelectorAll('article[data-testid="tweet"]')) {
    const link = a.querySelector('a[href*="/status/"] time')?.closest('a');
    const name = a.querySelector('[data-testid="User-Name"]');
    const handle = [...(name?.querySelectorAll('span') || [])].map(s => s.textContent).find(t => /^@\w+$/.test(t)) || '';
    const text = a.querySelector('[data-testid="tweetText"]')?.innerText || '';
    const time = a.querySelector('time')?.getAttribute('datetime') || '';
    if (link && text) out.push({ handle, time, text, url: 'https://x.com' + link.getAttribute('href') });
  }
  return out;
})()
"""


def sh(cmd, check=True):
    p = subprocess.run(cmd, capture_output=True, text=True)
    if check and p.returncode != 0:
        sys.exit(f"실패: {' '.join(cmd[:4])}\n{p.stdout}\n{p.stderr}")
    return p.stdout.strip()


def ag_json(args):
    out = sh([AG] + args)
    return json.loads(out[out.index("{"):])


class Tab:
    def __init__(self, ws_url):
        self.ws = websocket.create_connection(ws_url, timeout=15, suppress_origin=True)
        self.i = 0

    def eval(self, expr):
        self.i += 1
        self.ws.send(json.dumps({"id": self.i, "method": "Runtime.evaluate",
                                 "params": {"expression": expr, "returnByValue": True, "awaitPromise": True}}))
        while True:
            m = json.loads(self.ws.recv())
            if m.get("id") == self.i:
                return m.get("result", {}).get("result", {}).get("value")


def find_tab(prefix, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        try:
            tabs = json.load(urllib.request.urlopen(f"http://127.0.0.1:{FWD_PORT}/json", timeout=3))
            for t in tabs:
                if t.get("type") == "page" and t.get("url", "").startswith(prefix) and t.get("webSocketDebuggerUrl"):
                    return t
        except OSError:
            pass
        time.sleep(0.3)
    sys.exit(f"크롬 탭을 못 찾음: {prefix}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("query")
    ap.add_argument("--limit", type=int, default=10)
    ap.add_argument("--no-open", action="store_true")
    a = ap.parse_args()
    t0 = time.time()
    steps = []
    mark = lambda s, **k: steps.append({"step": s, "s": round(time.time() - t0, 2), **k})

    rd = ag_json(["ready"])
    if not rd.get("ready"):
        sys.exit("폰 준비 안 됨: " + "; ".join(b["human_action"] for b in rd.get("blockers", [])))
    serial = rd["device"]["serial"]
    sh(["adb", "-s", serial, "forward", f"tcp:{FWD_PORT}", "localabstract:chrome_devtools_remote"])

    url = "https://x.com/search?" + urllib.parse.urlencode({"q": a.query, "src": "typed_query", "f": "live"})
    ag_json(["--allow-control", "launch", "--uri", url])
    mark("open_search")

    tab = Tab(find_tab("https://x.com/search")["webSocketDebuggerUrl"])
    posts, seen = [], set()
    for _ in range(40):  # 결과가 뜰 때까지 (최대 약 8초)
        if tab.eval("document.querySelectorAll('article[data-testid=\"tweet\"]').length") or 0:
            break
        if "login" in (tab.eval("location.href") or ""):
            sys.exit("X 로그인이 필요합니다(폰 크롬)")
        time.sleep(0.2)
    mark("results_ready")

    # f=live가 로그인 리다이렉트로 빠지면 '인기' 탭이 열린다(2026-12-08 실측) — 최신 탭을 눌러 맞춘다.
    TAB_JS = "(() => { const t = [...document.querySelectorAll('[role=tab]')].find(e => e.getAttribute('aria-selected') === 'true'); return t ? t.innerText.trim() : ''; })()"
    if (tab.eval(TAB_JS) or "") not in ("최신", "Latest"):
        tab.eval("(() => { const a = [...document.querySelectorAll('[role=tab]')].find(e => /^(최신|Latest)$/.test(e.innerText.trim())); if (a) a.click(); })()")
        time.sleep(1.5)
    selected_tab = tab.eval(TAB_JS) or "unknown"
    mark("latest_tab", selected_tab=selected_tab)

    for _ in range(12):
        for p in tab.eval(HARVEST_JS) or []:
            if p["url"] not in seen:
                seen.add(p["url"]); posts.append(p)
        if len(posts) >= a.limit:
            break
        tab.eval("window.scrollBy({top: innerHeight * 0.85, behavior: 'smooth'})")
        time.sleep(0.9)
    posts = posts[: a.limit]
    mark("harvested", count=len(posts))
    if not posts:
        sys.exit(f"수집 0건: {steps}")

    now = datetime.now().strftime("%Y-%m-%d %H:%M")
    title = f"X 최신 글 — {a.query} ({now})"
    doc = json.loads(sh(["gws", "docs", "documents", "create", "--json", json.dumps({"title": title})]))
    doc_id = doc["documentId"]
    lines = [title, f"수집: 갤럭시 A53 · agent-galaxy · {len(posts)}건", ""]
    for i, p in enumerate(posts, 1):
        when = p["time"].replace("T", " ")[:16] + " UTC" if p["time"] else ""
        lines += [f"{i}. {p['handle']} · {when}", p["text"].strip(), p["url"], ""]
    sh(["gws", "docs", "+write", "--document", doc_id, "--text", "\n".join(lines)])
    doc_url = f"https://docs.google.com/document/d/{doc_id}/edit"
    mark("doc_saved")

    if not a.no_open:
        ag_json(["--allow-control", "launch", "--uri", doc_url])
        mark("doc_opened_on_phone")

    # 성공 신호: 최신 탭에서 모았고, 문서에 글이 실제로 들어갔다(문서 본문을 다시 읽어 첫 글 링크 확인).
    body = sh(["gws", "docs", "documents", "get", "--params", json.dumps({"documentId": doc_id})], check=False)
    in_doc = posts[0]["url"] in body
    verified = selected_tab in ("최신", "Latest") and in_doc
    print(json.dumps({"ok": True, "verified": verified,
                      "evidence": {"selected_tab": selected_tab, "count": len(posts), "first_post_in_doc": in_doc},
                      "posts": len(posts), "doc": doc_url, "total_s": round(time.time() - t0, 1),
                      "steps": steps, "first": posts[0]}, ensure_ascii=False))


if __name__ == "__main__":
    main()

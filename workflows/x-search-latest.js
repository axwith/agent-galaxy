// X 최신 탭 글 수집(폰 크롬, 로그인 필요) — 접근성 트리로 작성자·시각·본문을 모음
// @args { query: "Claude Code", limit: 10, max_scrolls: 8 }
// @success 최신 탭이 선택된 상태에서 글 1개 이상 — evidence.selected_tab, evidence.count
// 크롬이 웹 내용을 트리에 안 내보내면 NO_WEB_TREE로 멈춘다 → workflows/x_to_docs.py(크롬 개발자 도구로 직접 읽기)를 쓴다.
const t0 = Date.now();
const steps = [];
const mark = (name, extra) => steps.push(Object.assign({ step: name, s: +((Date.now() - t0) / 1000).toFixed(2) }, extra || {}));

android.ready({ throw: true });
const query = args.query || "Claude Code";
const limit = args.limit || 10;
android.openUri("https://x.com/search?q=" + encodeURIComponent(query) + "&src=typed_query&f=live");
mark("open_search");

const els = () => (android.read({ app_only: true }).elements || []);
const has = (list, re) => list.some(e => re.test(e.label || ""));

// 준비 대기: 로그인 화면이면 중단, 검색 탭이 보이면 진행
let list = [];
for (let i = 0; i < 25; i++) {
  list = els();
  const url = (list.find(e => e.role === "input" && /x\.com/.test(e.label || "")) || {}).label || "";
  if (/onboarding|login/.test(url)) throw new Error("X_LOGIN_REQUIRED: 크롬에서 x.com 로그인 필요");
  if (has(list, /^최신$|^Latest$/) && has(list, /^@\w+/)) break;
  android.sleep(300);
}
mark("results_ready");

// 최신 탭 보장 (리다이렉트로 f=live가 빠지는 경우)
const latest = list.find(e => /^최신$|^Latest$/.test(e.label || ""));
if (latest && !latest.selected) { const b = latest.bounds; android.tap({ x: b.x + b.width / 2, y: b.y + b.height / 2, coord_space: "pixel", label: "최신" }); android.sleep(1200); list = els(); }
const tabNow = list.find(e => /^(최신|Latest|인기|Top)$/.test(e.label || "") && e.selected);
const selected_tab = tabNow ? tabNow.label : (latest && latest.selected ? latest.label : "unknown");
mark("latest_tab", { selected_tab });

const TIME = /^(\d+(초|분|시간)( 전)?|\d+월 \d+일|\d{4}년 \d+월 \d+일|\d+[smh]|[A-Z][a-z]{2} \d+)$/;
const posts = [];
const seen = {};
function harvest(list) {
  let cur = null;
  for (const e of list) {
    const l = (e.label || "").trim();
    if (e.role === "text" && /^@\w{1,30}$/.test(l)) {
      cur = { handle: l, time: "", text: "" };
      continue;
    }
    if (!cur) continue;
    if (!cur.time && TIME.test(l)) { cur.time = l; continue; }
    if (cur.time && !cur.text && e.role === "text" && l.length > 20 && e.bounds && e.bounds.width > 500) {
      cur.text = l;
      const key = cur.handle + "|" + l.slice(0, 40);
      if (!seen[key]) { seen[key] = 1; posts.push(cur); }
      cur = null;
    }
  }
}
for (let i = 0; i <= (args.max_scrolls || 8) && posts.length < limit; i++) {
  if (i >= 2 && posts.length === 0) throw new Error("NO_WEB_TREE: 크롬이 페이지 내용을 접근성 트리에 내보내지 않음(또는 화면 꺼짐) — " + JSON.stringify(steps));
  harvest(i === 0 ? list : els());
  if (posts.length >= limit) break;
  android.swipe("up");
  android.sleep(700);
}
mark("harvested", { count: posts.length });

const verified = posts.length > 0 && /^(최신|Latest)$/.test(selected_tab);
({ ok: posts.length > 0, verified, evidence: { selected_tab, count: posts.length }, query,
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps, posts: posts.slice(0, limit) });

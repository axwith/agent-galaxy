// X(모바일 웹, 크롬 로그인 필요) 최신 글 검색 → 스크롤하며 글 수집. 중간 확인 없이 한 번에 돈다.
// args: { query: "Claude Code", limit: 10, max_scrolls: 8 }
const t0 = Date.now();
const steps = [];
const mark = (name, extra) => steps.push(Object.assign({ step: name, s: +((Date.now() - t0) / 1000).toFixed(2) }, extra || {}));

if (android.status().locked) throw new Error("LOCKED: 폰 잠금을 먼저 풀어 주세요");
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
mark("latest_tab");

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
  harvest(i === 0 ? list : els());
  if (posts.length >= limit) break;
  android.swipe("up");
  android.sleep(700);
}
mark("harvested", { count: posts.length });

({ ok: posts.length > 0, query, total_s: +((Date.now() - t0) / 1000).toFixed(2), steps, posts: posts.slice(0, limit) });

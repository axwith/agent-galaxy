// 유튜브 주제 검색 → (필터) → 결과 스크롤 → 영상 열기 → 재생 확인. 중간 확인 없이 한 번에 돈다.
// args: { query: "Claude Code", period: "week"|"today"|"month"|"", scrolls: 1, pick: "설명", shot: "/tmp/yt.png" }
const t0 = Date.now();
const steps = [];
const mark = (name, extra) => steps.push(Object.assign({ step: name, s: +((Date.now() - t0) / 1000).toFixed(2) }, extra || {}));

const st = android.status();
if (st.locked) throw new Error("LOCKED: 폰 잠금을 먼저 풀어 주세요");
mark("status");

const query = args.query || "Claude Code";
const sp = { today: "EgIIAg%253D%253D", week: "EgIIAw%253D%253D", month: "EgIIBA%253D%253D" }[args.period || "week"] || "";
const uri = "https://www.youtube.com/results?search_query=" + encodeURIComponent(query).replace(/%20/g, "+") + (sp ? "&sp=" + sp : "");
android.openUri(uri);
mark("open_search", { uri });

// 결과가 뜰 때까지 대기: 유튜브가 앞에 있고 검색창에 질의가 보이면 준비 완료
let ready = false;
for (let i = 0; i < 20 && !ready; i++) {
  const r = android.read({ app_only: true });
  ready = r.foreground_package === "com.google.android.youtube" &&
    (r.elements || []).some(e => (e.label || "").indexOf(query) >= 0);
  if (!ready) android.sleep(300);
}
mark("results_ready", { ready });

for (let i = 0; i < (args.scrolls ?? 1); i++) { android.swipe("up"); android.sleep(600); }
mark("scrolled");

if (args.shot !== false) android.screenshot(args.shot || "/tmp/yt-results.png");
mark("screenshot");

const tap = android.tapFind(args.pick || "광고가 아닌 첫 번째 영상의 썸네일 이미지");
mark("open_video", { x: tap.grounding && tap.grounding.x, y: tap.grounding && tap.grounding.y });

// 재생 화면 확인: 플레이어가 뜨면 '구독'·'좋아요' 같은 버튼이 트리에 나온다
let playing = false;
for (let i = 0; i < 15 && !playing; i++) {
  android.sleep(400);
  const r = android.read({ app_only: true });
  playing = (r.elements || []).some(e => /구독|좋아요|공유|Subscribe/.test(e.label || ""));
}
mark("player_ready", { playing });

({ ok: playing, total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

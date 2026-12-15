// 유튜브 주제 검색(기간 필터) → 결과 스크롤 → 영상 열기 → 재생 화면 확인
// @args { query: "Claude Code", period: "week"|"today"|"month"|"", scrolls: 1, pick: "설명", shot: "/path.png"|false, keep_playing: false }
// @success 검색 결과가 뜬 뒤 영상 화면의 플레이어 라벨(구독·좋아요·재생 위치)이 새로 보임 — evidence.player_labels
const t0 = Date.now();
const steps = [];
const mark = (name, extra) => steps.push(Object.assign({ step: name, s: +((Date.now() - t0) / 1000).toFixed(2) }, extra || {}));

android.ready({ throw: true });
mark("ready");

const query = args.query || "Claude Code";
const sp = { today: "EgIIAg%253D%253D", week: "EgIIAw%253D%253D", month: "EgIIBA%253D%253D" }[args.period || "week"] || "";
const uri = "https://www.youtube.com/results?search_query=" + encodeURIComponent(query).replace(/%20/g, "+") + (sp ? "&sp=" + sp : "");
// 작게 접힌 이전 영상 플레이어가 있으면 먼저 닫는다 — 떠 있으면 유튜브가 검색 주소를 받고도 이전 화면에
// 머물 때가 있다(2026-12-15 A53: 다시 열기 2번에도 검색어가 바뀌지 않음)
const closeMiniPlayer = () => {
  const el = (android.read({ app_only: true }).elements || []).find(e => (e.label || "") === "최소화된 플레이어 닫기");
  if (el) { android.tapEl(el); android.sleep(300); return true; }
  return false;
};
// (status() costs ~0.7 s per call; the tree read already tells which app is in front)
if (android.read({ app_only: true }).foreground_package === "com.google.android.youtube" && closeMiniPlayer()) mark("mini_player_closed");
android.openUri(uri);
mark("open_search", { uri });

// 결과가 뜰 때까지 대기: 유튜브가 앞에 있고 검색창에 질의가 보이면 준비 완료.
// 직전 영상 자리에 광고가 재생 중이면 유튜브가 검색 주소를 받고도 이동하지 않을 때가 있다
// (2026-12-15 A53: 20회 폴링 내내 이전 화면) — 3초 안에 안 뜨면 뒤로로 플레이어를 접고 주소를 다시 연다.
const resultsShown = () => {
  const r = android.read({ app_only: true });
  return r.foreground_package === "com.google.android.youtube" &&
    (r.elements || []).some(e => (e.label || "").indexOf(query) >= 0);
};
let ready = false;
for (let attempt = 0; attempt < 3 && !ready; attempt++) {
  if (attempt > 0) { android.back(); android.sleep(400); android.openUri(uri); mark("reopen_search", { attempt }); }
  const until = Date.now() + 3000;
  while (!ready && Date.now() < until) { ready = resultsShown(); if (!ready) android.sleep(250); }
}
mark("results_ready", { ready });
if (!ready) {
  ({ ok: true, verified: false, evidence: { reason: "SEARCH_RESULTS_NOT_SHOWN", query },
     total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });
} else {

for (let i = 0; i < (args.scrolls ?? 1); i++) { android.swipe("up"); android.sleep(600); }
mark("scrolled");

if (args.shot) { android.screenshot(args.shot); mark("screenshot"); }

// 작게 접힌 이전 영상 플레이어도 재생 위치 라벨을 가진다 — 탭 전에 이미 있던 라벨은 증거에서 뺀다
// 남은 작은 플레이어는 탭을 가리고, 재생 위치 라벨이 초마다 바뀌어 아래 '탭 전 라벨' 제외를 빠져나가
// 이전 영상이 성공 증거로 잡힌다(2026-12-15 A53 'Rust' 8회 중 3회 가짜 성공) — 탭 전에 한 번 더 닫는다
if (closeMiniPlayer()) mark("mini_player_closed_before_tap");
const PLAYER_RE = /구독|좋아요|공유|Subscribe|Like|Share|리믹스|Remix|\d+초 중 \d+|\d+:\d+ of \d+/;
// 재생 위치는 숫자를 지워 비교한다("0분 11초 중" → "#분 #초 중")
const norm = l => l.replace(/\d+/g, "#");
// 결과 고르기는 트리 우선: 영상 결과 라벨에는 "- 1시간 21분 3초 -" 같은 길이가 들어 있고 광고는 "스폰서"로
// 시작한다. 화면 인식은 큰 스폰서 광고 속 그림을 썸네일로 보고 눌러 크롬이 열렸다(2026-12-15 A53 8회 중 3회)
const DUR = / - (\d+시간 )?(\d+분 )?\d+초 - /;
const findResult = r => {
  const els = r.elements || [];
  // 검색창 아래부터 하단 메뉴(홈) 위까지가 누를 수 있는 구간이다
  const bar = els.find(e => e.label === query && e.bounds);
  const nav = els.find(e => e.label === "홈" && e.bounds);
  const top = bar ? bar.bounds.y + bar.bounds.height + 20 : 260;
  const bottom = nav ? nav.bounds.y - 20 : 2100;
  for (const e of els) {
    const l = e.label || "", b = e.bounds;
    if (!e.clickable || !b || !DUR.test(l) || /^스폰서|광고|Sponsored|^Ad /.test(l)) continue;
    // 썸네일(결과 칸 위쪽 약 60%) 중 화면에 보이는 높이가 250px 이상이어야 누른다 — 하단 메뉴 바로 위에
    // 띠처럼 걸린 결과를 누르면 빗나갔다(2026-12-15 A53 8회 중 1회)
    const y0 = Math.max(b.y, top), y1 = Math.min(b.y + b.height * 0.6, bottom);
    if (y1 - y0 >= 250) return { el: e, x: Math.round(b.x + b.width / 2), y: Math.round((y0 + y1) / 2) };
  }
  return null;
};
let beforeRead = android.read({ app_only: true });
let pick = args.pick ? null : findResult(beforeRead);
if (!args.pick && !pick) {
  android.swipe("up"); android.sleep(600);
  beforeRead = android.read({ app_only: true }); pick = findResult(beforeRead);
  mark("scrolled_for_result", { found: !!pick });
}
const labelsBefore = new Set((beforeRead.elements || []).map(e => norm(e.label || "")).filter(l => PLAYER_RE.test(l)));
const pickEl = pick && pick.el;
let tap;
if (pick) {
  android.tap({ x: pick.x, y: pick.y, coord_space: "pixel" });
  tap = { grounding: { x: pick.x, y: pick.y }, title: pickEl.label.split(" - ")[0] };
} else {
  tap = android.tapFind(args.pick || "광고가 아닌 첫 번째 영상의 썸네일 이미지");
}
mark("open_video", { x: tap.grounding && tap.grounding.x, y: tap.grounding && tap.grounding.y, by: pickEl ? "tree" : "vision", title: tap.title });

// 재생 화면 확인: 일반 영상은 구독·좋아요 버튼이 트리에 나온다. 쇼츠는 액티비티가 그대로이고 버튼 라벨이
// 트리에 안 나올 수 있어(A53 2026-12-09 실측) 재생 위치 라벨("1분 23초 중 0분 44초")도 증거로 받는다
const PLAYER = /구독|좋아요|공유|Subscribe|Like|Share|리믹스|Remix|\d+초 중 \d+|\d+:\d+ of \d+/;
// 유튜브는 영상을 열어도 액티비티가 그대로라(쇼츠 포함) 트리 라벨만으로 판정한다 — 반복마다 status()를 부르지 않는다
let fg = "", labels = [];
for (let i = 0; i < 15; i++) {
  android.sleep(300);
  const r = android.read({ app_only: true });
  fg = r.foreground_package || "";
  labels = (r.elements || []).map(e => e.label || "").filter(l => PLAYER.test(l) && !labelsBefore.has(norm(l))).slice(0, 5);
  if (labels.length) break;
}
const verified = fg === "com.google.android.youtube" && labels.length > 0;
mark("player_check", { verified });
// 재생 화면을 연 채로 두면 다음에 홈으로 나갈 때 화면 속 화면(PiP) 창이 떠서 다른 앱의 버튼을 가린다
// (2026-12-14 A53: 스톱워치 '계속' 버튼을 덮어 탭이 빗나감) — 확인이 끝나면 일시정지, 뒤로(접기), 작은 플레이어 닫기까지 한다(뒤로만 하면 재생이 이어져 홈에서 PiP가 뜨고, 남은 작은 플레이어는 다음 검색을 막는다)
if (args.keep_playing !== true) { android.key("media_pause"); android.back(); android.sleep(300); closeMiniPlayer(); mark("player_closed"); }

  ({ ok: true, verified, evidence: { foreground: fg, player_labels: labels },
     total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });
}

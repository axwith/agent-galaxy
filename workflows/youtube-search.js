// 유튜브 주제 검색(기간 필터) → 결과 스크롤 → 영상 열기 → 재생 화면 확인
// @args { query: "Claude Code", period: "week"|"today"|"month"|"", scrolls: 1, pick: "설명", shot: "/path.png"|false, keep_playing: false }
// @success 영상 화면으로 바뀜(액티비티 변경 또는 플레이어 버튼) — evidence.activity_before/after, evidence.player_labels
const t0 = Date.now();
const steps = [];
const mark = (name, extra) => steps.push(Object.assign({ step: name, s: +((Date.now() - t0) / 1000).toFixed(2) }, extra || {}));

android.ready({ throw: true });
mark("ready");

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

if (args.shot) { android.screenshot(args.shot); mark("screenshot"); }

const before = android.status().foreground || {};
const tap = android.tapFind(args.pick || "광고가 아닌 첫 번째 영상의 썸네일 이미지");
mark("open_video", { x: tap.grounding && tap.grounding.x, y: tap.grounding && tap.grounding.y });

// 재생 화면 확인: 일반 영상은 구독·좋아요 버튼이 트리에 나온다. 쇼츠는 액티비티가 그대로이고 버튼 라벨이
// 트리에 안 나올 수 있어(A53 2026-12-09 실측) 재생 위치 라벨("1분 23초 중 0분 44초")도 증거로 받는다
const PLAYER = /구독|좋아요|공유|Subscribe|Like|Share|리믹스|Remix|\d+초 중 \d+|\d+:\d+ of \d+/;
let after = {}, labels = [];
for (let i = 0; i < 15; i++) {
  android.sleep(400);
  after = android.status().foreground || {};
  labels = (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(l => PLAYER.test(l)).slice(0, 5);
  if (labels.length || (after.primary_activity && after.primary_activity !== before.primary_activity)) break;
}
const verified = after.primary_package === "com.google.android.youtube" &&
  (labels.length > 0 || (!!after.primary_activity && after.primary_activity !== before.primary_activity));
mark("player_check", { verified });
// 재생 화면을 연 채로 두면 다음에 홈으로 나갈 때 화면 속 화면(PiP) 창이 떠서 다른 앱의 버튼을 가린다
// (2026-12-14 A53: 스톱워치 '계속' 버튼을 덮어 탭이 빗나감) — 확인이 끝나면 일시정지하고 뒤로 가서 플레이어를 접는다(뒤로만 하면 재생이 이어져 홈에서 PiP가 뜬다)
if (args.keep_playing !== true) { android.key("media_pause"); android.back(); mark("player_closed"); }

({ ok: true, verified, evidence: { activity_before: before.primary_activity, activity_after: after.primary_activity, player_labels: labels },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

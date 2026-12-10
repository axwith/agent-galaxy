// Play 스토어에서 앱 검색(한글 가능, 설치는 안 함)
// @args { query: "계산기" }
// @success 검색 결과 라벨 2개 이상에 검색어가 보임 — evidence.hits
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const query = args.query || "계산기";
const labels = () => (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(Boolean);

android.ready({ throw: true });
// https 앱 링크로 Play 스토어 검색 결과를 연다(market: 주소는 사용자 지정 스킴이라 승인 필요로 막힌다, 2026-12-11)
android.openUri("https://play.google.com/store/search?q=" + encodeURIComponent(query) + "&c=apps");
mark("open");

let hits = [];
for (let i = 0; i < 30; i++) {
  hits = labels().filter(l => l.indexOf(query) >= 0);
  if (hits.length >= 2) break;
  android.sleep(300);
}
mark("results", { n: hits.length });
({ ok: true, verified: hits.length >= 2, evidence: { query, hits: hits.slice(0, 4).map(h => h.slice(0, 40)) },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

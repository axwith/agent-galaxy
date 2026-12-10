// 크롬에서 구글 검색(한글 가능) 결과 페이지 열기
// @args { query: "안드로이드 접근성 서비스" }
// @success 크롬이 앞에 있고 주소창 또는 페이지 라벨에 검색어가 보임 — evidence.matched
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const query = args.query || "안드로이드 접근성 서비스";

android.ready({ throw: true });
// 주소창을 누르고 타이핑하는 대신 결과 주소를 바로 연다(딥링크가 가장 빠르다, apps.md)
android.openUri("https://www.google.com/search?q=" + encodeURIComponent(query));
mark("open");

// 검색어의 첫 낱말로 확인한다(크롬은 웹 본문을 트리에 안 내보낼 때가 있어 주소창 라벨도 본다)
const word = query.split(/\s+/)[0];
let matched = null, pkg = "";
for (let i = 0; i < 30 && !matched; i++) {
  const r = android.read({ app_only: true });
  pkg = r.foreground_package || "";
  matched = pkg === "com.android.chrome" ? (r.elements || []).map(e => e.label || "").find(l => l.indexOf(word) >= 0) || null : null;
  if (!matched) android.sleep(300);
}
mark("results", { matched });
({ ok: true, verified: !!matched, evidence: { query, foreground: pkg, matched },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

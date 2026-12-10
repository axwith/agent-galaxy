// 시계 앱 세계 시각 목록을 스크롤하며 끝까지 모으기(중복 제거) — 목록 수집의 기본형
// @args { max_scrolls: 8 }
// @success 도시 1개 이상을 모았고, 더 내려도 새 항목이 없어 끝까지 봤음 — evidence.cities, evidence.reached_end
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const labels = () => (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(Boolean);
const waitLabel = (re, tries) => { for (let i = 0; i < (tries || 20); i++) { const l = labels().find(x => re.test(x)); if (l) return l; android.sleep(300); } return null; };

android.ready({ throw: true });
android.launch("com.sec.android.app.clockpackage");
// 탭 이름은 기기·버전마다 "세계시각"/"세계 시각"(A53 One UI 8은 붙여 씀, 2026-12-11)
const tab = waitLabel(/^세계\s?시각$/);
if (!tab) throw new Error("WORLD_CLOCK_TAB_NOT_FOUND");
android.tap(`text="${tab}"`);
android.sleep(800);
// 세계시각 첫 진입 때 "현재 위치정보 사용" 동의 창이 뜰 수 있다 — 사람 대신 동의하지 않고 "취소"로 닫는다
const consent = labels().some(l => /현재 위치정보 사용/.test(l));
if (consent) { android.tap('text="취소"'); android.sleep(600); }
mark("world_clock_tab", { consent_declined: consent });

// 한 도시가 라벨 여러 개로 나뉜다(A53 2026-12-11): "런던", "9시간 늦음, 어제", "오후", "3:15".
// 시차 라벨("N시간 늦음/빠름" 또는 "현재 시간대") 바로 앞이 도시, 뒤의 오전/오후 + 시각이 그 도시 시각이다
const OFFSET = /(시간 (늦음|빠름)|현재 시간대)/;
const rowsOnScreen = () => {
  const ls = labels(), out = [];
  for (let i = 1; i < ls.length; i++) {
    if (!OFFSET.test(ls[i])) continue;
    const time = ls.slice(i + 1, i + 3).join(" ").match(/(오전|오후)?\s*\d{1,2}:\d{2}/);
    out.push(ls[i - 1] + " — " + ls[i] + (time ? " — " + time[0].trim() : ""));
  }
  return out;
};
const seen = new Set(), rows = [];
let still = 0;
for (let i = 0; i <= (args.max_scrolls ?? 8); i++) {
  const before = seen.size;
  for (const l of rowsOnScreen()) if (!seen.has(l)) { seen.add(l); rows.push(l); }
  still = seen.size === before ? still + 1 : 0;
  if (still >= 2) break;            // 두 번 내려도 새 줄이 없으면 끝
  android.scroll("down");
  android.sleep(300);
}
mark("collected", { n: rows.length });
({ ok: true, verified: rows.length > 0 && still >= 2, evidence: { cities: rows.slice(0, 30), reached_end: still >= 2 },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

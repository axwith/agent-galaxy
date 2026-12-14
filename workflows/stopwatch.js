// 시계 앱 스톱워치를 N초 돌리고 늘어난 시간 확인 (삼성 시계, 초기화는 위험 단어라 하지 않음)
// @args { seconds: 3 }
// @success 시작 전보다 늘어난 시간이 요청한 초 ±2.5초 안 — evidence.elapsed_s
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const secs = args.seconds || 3;
const TIME = /\d+(?:\.\d+)?초/;
const toSecs = (s) => { const m = (s || "").match(/(?:(\d+)분\s*)?(\d+(?:\.\d+)?)초/); return m ? (+(m[1] || 0)) * 60 + +m[2] : 0; };

android.ready({ throw: true });
android.launch("com.sec.android.app.clockpackage");
const tab = android.waitFor("스톱워치");
if (!tab) throw new Error("STOPWATCH_TAB_NOT_FOUND");
android.tapEl(tab);

// "초기화"는 위험 단어 차단에 걸린다(승인 필요) — 지우지 않고 시작 전 값과의 차이로 잰다.
// 한 번 읽은 화면에서 시작 전 시간과 시작 버튼을 함께 찾는다(멈춰 있으면 버튼 이름이 '계속'이고 트리에 있다).
android.sleep(300);
const els = android.read({ app_only: true }).elements || [];
const before = toSecs((els.find(e => TIME.test(e.label || "")) || {}).label);
const btn = els.find(e => /^(시작|계속)$/.test(e.label || ""));
mark("stopwatch_tab", { before, button: btn ? btn.label : null });

// 버튼이 트리에 없으면(처음 상태) 화면 인식으로 찾는다 — 같은 화면이면 좌표 기억(cache)으로 다음부터 모델을 안 부른다
let x, y;
if (btn) { android.tapEl(btn); x = btn.bounds.x + btn.bounds.width / 2; y = btn.bounds.y + btn.bounds.height / 2; }
else { const r = android.tapFind("시작 버튼"); x = r.grounding.x; y = r.grounding.y; mark("found", { cached: !!r.cached }); }
mark("started", { x, y });
android.sleep(secs * 1000);
android.tap({ x, y, coord_space: "pixel" });   // 시작 버튼 자리가 중지 버튼 자리
mark("stopped");

const shownEl = android.waitFor(TIME, { timeout_ms: 3000 });
const shown = shownEl ? shownEl.label : "";
const elapsed = shown ? +(toSecs(shown) - before).toFixed(2) : null;
mark("read", { shown });
({ ok: true, verified: elapsed !== null && Math.abs(elapsed - secs) <= 2.5, evidence: { elapsed_s: elapsed, label: shown },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

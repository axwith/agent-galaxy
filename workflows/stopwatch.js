// 시계 앱 스톱워치를 N초 돌리고 늘어난 시간 확인 (삼성 시계, 초기화는 위험 단어라 하지 않음)
// @args { seconds: 3 }
// @success 시작 전보다 늘어난 시간이 요청한 초 ±2.5초 안 — evidence.elapsed_s
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const els = () => android.read({ app_only: true }).elements || [];
const labels = () => els().map(e => e.label || "").filter(Boolean);
const waitLabel = (re, tries) => { for (let i = 0; i < (tries || 20); i++) { const l = labels().find(x => re.test(x)); if (l) return l; android.sleep(300); } return null; };
const secs = args.seconds || 3;

android.ready({ throw: true });
android.launch("com.sec.android.app.clockpackage");
if (!waitLabel(/^스톱워치$/)) throw new Error("STOPWATCH_TAB_NOT_FOUND");
android.tap('text="스톱워치"');
android.sleep(400);
// "초기화"는 위험 단어 차단에 걸린다(승인 필요) — 지우지 않고 시작 전 값과의 차이로 잰다
const toSecs = (s) => { const m = (s || "").match(/(?:(\d+)분\s*)?(\d+(?:\.\d+)?)초/); return m ? (+(m[1] || 0)) * 60 + +m[2] : 0; };
const before = toSecs(labels().find(l => /\d+(?:\.\d+)?초/.test(l)));
mark("stopwatch_tab", { before });

// 시작 버튼은 트리에 없을 때가 있어(A53 2026-12-07) 좌표를 한 번 찾아 두고 같은 자리를 시작·중지에 쓴다
const start = els().find(e => /^시작$/.test(e.label || ""));
let x, y;
if (start && start.bounds) { x = start.bounds.x + start.bounds.width / 2; y = start.bounds.y + start.bounds.height / 2; }
else { const loc = android.locate("시작 버튼"); x = loc.x; y = loc.y; }
android.tap({ x, y, coord_space: "pixel" });
mark("started", { x, y });
android.sleep(secs * 1000);
android.tap({ x, y, coord_space: "pixel" });
mark("stopped");

const shown = waitLabel(/\d+(?:\.\d+)?초/, 10) || "";
const elapsed = shown ? +(toSecs(shown) - before).toFixed(2) : null;
mark("read", { shown });
({ ok: true, verified: elapsed !== null && Math.abs(elapsed - secs) <= 2.5, evidence: { elapsed_s: elapsed, label: shown },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

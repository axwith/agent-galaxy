// 설정 → 배터리 화면에서 배터리 잔량(%) 읽기
// @args {}
// @success 배터리 화면에서 "NN%" 라벨을 읽음 — evidence.percent, evidence.label
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const labels = () => (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(Boolean);
const waitLabel = (re, tries) => { for (let i = 0; i < (tries || 20); i++) { const l = labels().find(x => re.test(x)); if (l) return l; android.sleep(300); } return null; };
const scrollTo = (re) => { for (let i = 0; i < 8; i++) { if (labels().some(x => re.test(x))) return true; android.scroll("down"); android.sleep(250); } return false; };

android.ready({ throw: true });
android.launch("com.android.settings");
// 설정이 하위 화면에 머물러 있으면 첫 화면("설정 검색")이 보일 때까지 뒤로
for (let i = 0; i < 4 && !waitLabel(/^설정 검색$/, 4); i++) android.back();
if (!waitLabel(/^설정 검색$/, 10)) throw new Error("SETTINGS_HOME_NOT_FOUND");
const later = labels().find(x => /^나중에$/.test(x)); if (later) android.tap('text="나중에"');
mark("settings_home");

if (!scrollTo(/^배터리$/)) throw new Error("BATTERY_MENU_NOT_FOUND");
android.tap('text="배터리"');
mark("battery_open");

const label = waitLabel(/^\d{1,3}\s*%/, 20) || waitLabel(/\d{1,3}\s*%/, 5);
const m = label && label.match(/(\d{1,3})\s*%/);
mark("read", { label });
({ ok: true, verified: !!m, evidence: { percent: m ? +m[1] : null, label },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

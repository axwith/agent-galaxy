// 설정 → 휴대전화 정보 → 소프트웨어 정보에서 Android 버전 읽기
// @args {}
// @success "Android 버전" 항목 옆 숫자를 읽음 — evidence.android_version
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));

android.ready({ throw: true });
// 설정 첫 화면을 거치지 않고 인텐트로 '휴대전화 정보'를 바로 연다(화면을 거치면 약 5초, 인텐트 약 1초 — A53 2026-12-09)
android.openSettings("DEVICE_INFO_SETTINGS");
const sw = android.scrollTo(/^소프트웨어 정보/);
if (!sw) throw new Error("SOFTWARE_INFO_NOT_FOUND");
mark("about_phone");
android.tapEl(sw);
if (!android.waitFor(/^Android 버전/)) throw new Error("ANDROID_VERSION_NOT_FOUND");
mark("software_info");

const ls = (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(Boolean);
const i = ls.findIndex(l => l.startsWith("Android 버전"));
const near = ls.slice(i, i + 3).join(" ");
const m = near.match(/\b(\d{2})\b/);
({ ok: true, verified: !!m, evidence: { android_version: m ? m[1] : null, labels: ls.slice(i, i + 3) },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

// 설정 → 휴대전화 정보 → 소프트웨어 정보에서 Android 버전 읽기
// @args {}
// @success "Android 버전" 항목 옆 숫자를 읽음 — evidence.android_version
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
const labels = () => (android.read({ app_only: true }).elements || []).map(e => e.label || "").filter(Boolean);
const waitLabel = (re, tries) => { for (let i = 0; i < (tries || 20); i++) { const l = labels().find(x => re.test(x)); if (l) return l; android.sleep(300); } return null; };
const scrollTo = (re) => { for (let i = 0; i < 10; i++) { const l = labels().find(x => re.test(x)); if (l) return l; android.scroll("down"); android.sleep(250); } return null; };

android.ready({ throw: true });
android.launch("com.android.settings");
for (let i = 0; i < 4 && !waitLabel(/^설정 검색$/, 4); i++) android.back();
if (!waitLabel(/^설정 검색$/, 10)) throw new Error("SETTINGS_HOME_NOT_FOUND");
mark("settings_home");

const about = scrollTo(/^휴대전화 정보/);
if (!about) throw new Error("ABOUT_PHONE_NOT_FOUND");
android.tap(`text="${about}"`);
if (!waitLabel(/^소프트웨어 정보/)) throw new Error("SOFTWARE_INFO_NOT_FOUND");
mark("about_phone");
const sw = scrollTo(/^소프트웨어 정보/);
android.tap(`text="${sw}"`);
if (!waitLabel(/^Android 버전/)) throw new Error("ANDROID_VERSION_NOT_FOUND");
mark("software_info");

const ls = labels();
const i = ls.findIndex(l => l.startsWith("Android 버전"));
const near = ls.slice(i, i + 3).join(" ");
const m = near.match(/\b(\d{2})\b/);
({ ok: true, verified: !!m, evidence: { android_version: m ? m[1] : null, labels: ls.slice(i, i + 3) },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

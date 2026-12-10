// 앱을 열고 화면이 준비될 때까지 기다리기(다른 워크플로의 첫 단계로 쓰는 기본형)
// @args { package: "com.sec.android.app.clockpackage", ready: "스톱워치" }
// @success 앱이 앞에 오고, ready를 주면 그 글자가 보임 — evidence.foreground, evidence.ready_label
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: +((Date.now() - t0) / 1000).toFixed(2) }, x || {}));
if (!args.package) throw new Error("args.package is required");
const re = args.ready ? new RegExp(args.ready) : null;

android.ready({ throw: true });
android.launch(args.package);
mark("launch");
let fg = "", label = null;
for (let i = 0; i < 30; i++) {
  const r = android.read({ app_only: true });
  fg = r.foreground_package || "";
  if (fg === args.package) {
    label = re ? (r.elements || []).map(e => e.label || "").find(l => re.test(l)) || null : "(ready 조건 없음)";
    if (label) break;
  }
  android.sleep(300);
}
mark("ready", { foreground: fg, label });
({ ok: true, verified: fg === args.package && !!label, evidence: { foreground: fg, ready_label: label },
   total_s: +((Date.now() - t0) / 1000).toFixed(2), steps });

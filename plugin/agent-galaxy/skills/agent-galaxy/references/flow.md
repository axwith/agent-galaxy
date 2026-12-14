# flow — 여러 단계 작업은 스크립트 하나로

원칙: 단계가 2개 이상이면 한 단계씩 명령→확인을 반복하지 않는다. 작업 전체를 JS 워크플로 하나로 짜서 한 번에 돌리고 결과 JSON만 본다. 판단이 필요한 곳은 코드 안의 대기·조건·`tapFind`/`locateMany`로 처리한다.

순서
1. 보관함부터 찾는다: `agent-galaxy script --list` (MCP `script` + `list_only`). 목록에는 내장 워크플로(실기기 검증본)와 사용자 보관함 `~/.config/agent-galaxy/workflows/*.js`가 함께 나오고, 항목마다 `stats`(통과 `verified_runs`·실패 `failed_runs`·마지막 성공일)가 붙는다. 같은 이름이면 사용자 것이 먼저다. 앱 이름이 나오면 references/apps.md의 경로도 본다.
2. 딱 맞는 게 있으면 `--name <이름>`으로 바로 돌린다.
3. 없으면 **가장 비슷한 워크플로를 레퍼런스로 꺼내** 고쳐 쓴다: `agent-galaxy script --show <이름>` (MCP `script` + `show`). 앱이 같거나(딥링크·준비 신호), 동작이 같은(검색어 입력·스크롤 수집·확인 신호) 것을 고른다. 통과 횟수가 많은 것을 우선한다. 처음부터 새로 짜는 것은 맞는 레퍼런스가 없을 때만이다(아래 골격). 설계에 화면 정보가 필요하면 `observe`를 한 번만 하고 바로 짠다.
4. 실행하면서 저장까지: `agent-galaxy --allow-control script --file <경로> --save <이름> --args '{...}'` (MCP `script`의 `file`/`code` + `save`). 결과가 `verified:true`면 그 자리에서 보관함에 저장되고(`vault.saved: true`), 아니면 저장하지 않는다(`vault.reason: NOT_VERIFIED`). 이전의 "세 번 연속 통과해야 저장" 규칙은 폐기했다(2026-12-11) — 한 번 성공하면 저장하고, 이후 `--name`으로 돌릴 때마다 통과·실패 횟수가 쌓여 믿을 만한지 보인다.
5. 결과의 `verified`·`evidence`로 성공을 판정한다. 실패하면 `steps`의 마지막 단계만 고쳐 다시 돌린다. 화면을 다시 한 단계씩 만지지 않는다. 저장된 워크플로가 실패하면 고쳐서 같은 이름으로 `--save` 해 덮어쓴다.
6. **화면의 개인 정보(메시지·계좌·연락처)는 스크립트·보관함·결과 파일에 옮기지 않는다.** 스크립트는 화면에서 읽고 쓰기만 하고 데이터를 저장하지 않는다.

SDK (`android.*`, 모두 동기)
- 준비: `ready({throw:true, grounding})` — 막히면 사람 할 일과 함께 예외
- 읽기: `status()`, `read({app_only})` → `{foreground_package, elements[{label,role,bounds,selected}]}`, `find(selector)`, `observe(opts)`, `screenshot(path)`
- 기다리기·찾기(빠른 길): `waitFor("정확한 라벨"|/정규식/, {timeout_ms})` → 요소 또는 null, `scrollTo(라벨|/정규식/, {max})` → 내리며 찾은 요소, `tapEl(요소)` → 이미 읽은 요소를 바로 탭(글자 선택자 탭은 내부에서 화면을 한 번 더 읽어 약 0.5초 더 든다). 고정 `sleep` 대신 이걸 쓴다.
- 설정 하위 화면은 `openSettings("DEVICE_INFO_SETTINGS")`처럼 인텐트로 바로 연다(`android.settings.*`만 허용). 화면을 거쳐 누르는 것보다 4초쯤 빠르다.
- 말로 찾기: `locate(설명)` → `{x,y,element}`, `locateMany([설명,…])` → 한 번 찍은 화면에서 여러 대상, `tapFind(설명, {confirm_risky, cache})`(위험 단어 차단 포함). `tapFind`는 같은 앱·같은 화면 배치(숫자만 다른 것은 같다고 봄)에서 같은 설명이면 전에 찾은 좌표를 다시 써서 모델을 부르지 않는다(결과 `cached:true`, 끄기 `{cache:false}`). 화면 정보(트리)에 있는 버튼은 `waitFor`+`tapEl`이 가장 빠르니 모델은 트리에 없을 때만 쓴다.
- 손: `tap("text=\"확인\""|{x,y})`(바뀐 화면을 `screen`으로 돌려줌, `{no_wait:true}`로 끔), `type(text)`(결과에 `value_before`·`value_changed`·`warning`), `swipe("up")`, `scroll(dir)`, `key(k)`, `back()`, `home()`, `launch(pkg)`, `openUri(uri)`
- 기타: `sleep(ms)`, `log(...)`, `args`, `Date.now()`

골격 (첫 줄 주석이 `--list` 설명이 된다)
```js
// 무엇을 하는지 한 줄
// @args { query: "..." }
// @success 성공 신호 한 줄
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: (Date.now() - t0) / 1000 }, x || {}));
android.ready({ throw: true });
android.openUri("...");                       // 딥링크가 가장 빠르다(apps.md)
for (let i = 0; i < 20; i++) {                 // 고정 sleep 대신 준비 신호 폴링
  const r = android.read({ app_only: true });
  if ((r.elements || []).some(e => /기대 라벨/.test(e.label || ""))) break;
  android.sleep(300);
}
mark("ready");
android.tapFind("누를 대상 설명"); mark("tap");
const ok = /* 성공 신호를 실제로 확인 */ true;
({ ok: true, verified: ok, evidence: { /* 확인한 근거 */ }, total_s: (Date.now() - t0) / 1000, steps });
```

레퍼런스: `script --list`의 내장 워크플로(실행 파일에 들어 있어 설치만 하면 보인다)와 저장소 `workflows/`의 예제. 크롬 웹페이지 안을 읽어야 하는 작업(`x_to_docs.py`)은 JS SDK로 웹 DOM을 못 읽어 파이썬+크롬 개발자 도구 연결로 짠다 — references/apps.md.

- 정해진 단계 묶음(조건 없음): `agent-galaxy --allow-control batch steps.json`
- 결제·송금·발송·삭제 단계는 `confirm_risky`를 기본 false로 두고 사람의 승인 원문이 있을 때만 켠다.

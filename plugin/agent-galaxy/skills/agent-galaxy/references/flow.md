# flow — 여러 단계 작업은 스크립트 하나로

원칙: 단계가 2개 이상이면 한 단계씩 명령→확인을 반복하지 않는다. 작업 전체를 JS 워크플로 하나로 짜서 한 번에 돌리고 결과 JSON만 본다. 판단이 필요한 곳은 코드 안의 대기·조건·`tapFind`/`locateMany`로 처리한다.

순서
1. 보관함부터 찾는다: `agent-galaxy script --list` (MCP `script` + `list_only`). 사용자 보관함 `~/.config/agent-galaxy/workflows/*.js`가 같은 이름의 내장 스크립트보다 먼저다. 앱 이름이 나오면 references/apps.md의 경로를 먼저 본다.
2. 없으면 짠다(아래 골격). 설계에 화면 정보가 필요하면 `observe`를 한 번만 하고 바로 짠다.
3. 실행: `agent-galaxy --allow-control script --file <경로> --args '{"query":"..."}'` (또는 `--name <이름>`, MCP `script`의 `file`/`name`/`code`).
4. 결과의 `verified`·`evidence`로 성공을 판정한다. 실패하면 `steps`의 마지막 단계만 고쳐 다시 돌린다. 화면을 다시 한 단계씩 만지지 않는다.
5. 새로 짠 워크플로는 **세 번 연속 `verified:true`가 나와야** 보관함에 저장한다: `agent-galaxy script --save <이름> --file <경로>`. 한 번 통과는 느린 화면에서 깨질 수 있다.
6. **화면의 개인 정보(메시지·계좌·연락처)는 스크립트·보관함·결과 파일에 옮기지 않는다.** 스크립트는 화면에서 읽고 쓰기만 하고 데이터를 저장하지 않는다.

SDK (`android.*`, 모두 동기)
- 준비: `ready({throw:true, grounding})` — 막히면 사람 할 일과 함께 예외
- 읽기: `status()`, `read({app_only})` → `{foreground_package, elements[{label,role,bounds,selected}]}`, `find(selector)`, `observe(opts)`, `screenshot(path)`
- 말로 찾기: `locate(설명)` → `{x,y,element}`, `locateMany([설명,…])` → 한 번 찍은 화면에서 여러 대상, `tapFind(설명, {confirm_risky})`(위험 단어 차단 포함)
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

예제: 저장소 `workflows/` — `youtube-search.js`, `x-search-latest.js`, `x_to_docs.py`.

- 정해진 단계 묶음(조건 없음): `agent-galaxy --allow-control batch steps.json`
- 결제·송금·발송·삭제 단계는 `confirm_risky`를 기본 false로 두고 사람의 승인 원문이 있을 때만 켠다.

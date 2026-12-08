# flow — 여러 단계 작업은 코드 모드로

원칙: 단계가 2개 이상이면 Claude가 한 단계씩 명령→확인을 반복하지 않는다(단계마다 10~20초 추론 지연). 작업 전체를 JS 워크플로 하나로 짜고 `script`로 한 번에 돌린다. 판단이 필요한 곳은 코드 안의 대기·조건·`tapFind`로 처리하고, 결과(JSON)만 받아 본다.

순서
1. 설계(필요하면 관찰 1회): 앱 진입 경로(딥링크 > launch), 화면 준비 신호(트리 라벨), 누를 대상(선택자 > `tapFind` 설명), 성공 신호를 정한다.
2. 이미 있는 워크플로부터 찾는다: `agent-galaxy script --list`, 저장소 `~/agent-galaxy/workflows/*.js`.
3. 없으면 `workflows/<이름>.js`로 새로 짠다(아래 골격). 대기는 고정 sleep 대신 `read()` 폴링, 각 단계 시각을 `steps`에 남긴다.
4. 실행: `agent-galaxy --allow-control script --code "$(cat ~/agent-galaxy/workflows/<이름>.js)" --args '{"query":"..."}'`
   (데몬 `agent-galaxy --allow-control daemon start`를 먼저 띄워 두면 빠르다.)
5. 실패하면 `steps`의 마지막 단계만 고쳐 다시 돌린다. 화면을 다시 하나씩 만지지 않는다.

SDK (`android.*`, 모두 동기)
- 읽기: `status()`, `read({app_only})` → `{foreground_package, elements[{ref,role,label,bounds}]}`, `find(selector)`, `observe(opts)`, `screenshot(path)`
- 말로 찾기: `locate(설명)` → `{x,y,element}`, `tapFind(설명, {confirm_risky})` (위험 라벨 게이트 포함)
- 손: `tap("text=\"확인\""|{ref|x,y})`, `type(text)`, `swipe("up")`, `scroll(dir)`, `key(k)`, `back()`, `home()`, `launch(pkg)`, `openUri(uri)`
- 기타: `sleep(ms)`, `log(...)`, `args`(--args JSON), `Date.now()`

골격
```js
const t0 = Date.now(), steps = [];
const mark = (s, x) => steps.push(Object.assign({ step: s, s: (Date.now() - t0) / 1000 }, x || {}));
if (android.status().locked) throw new Error("LOCKED");
android.openUri("...");                       // 또는 launch(pkg)
for (let i = 0; i < 20; i++) {                 // 준비 신호 폴링
  const r = android.read({ app_only: true });
  if ((r.elements || []).some(e => /기대 라벨/.test(e.label || ""))) break;
  android.sleep(300);
}
mark("ready");
android.tapFind("누를 대상 설명"); mark("tap");
({ ok: true, total_s: (Date.now() - t0) / 1000, steps });
```

있는 워크플로
- `youtube-search.js` — 유튜브 주제 검색(기간 필터)·스크롤·영상 열기·재생 확인. args `query`, `period`(today|week|month), `scrolls`, `pick`.

기타
- 정해진 단계 묶음(조건 없음): `agent-galaxy --allow-control batch steps.json`
- 조건 대기 단독: `agent-galaxy wait --text "완료" --timeout 15`
- 실기기 회귀 시험: `python3 ~/agent-galaxy/scripts/cases_rust.py ./target/release/agent-galaxy out.json`
- 결제·송금·발송·삭제 단계는 워크플로에 넣더라도 `confirm_risky`를 기본 false로 두고, 오너 승인 원문이 있을 때만 켠다.

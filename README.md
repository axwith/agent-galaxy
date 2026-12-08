# agent-galaxy

AI 에이전트(Claude Code·Codex 등)가 **실제 안드로이드 폰**을 보고, 찾고, 누르고, 입력하게 해 주는 Rust CLI·MCP 서버입니다. 맥에서 ADB(USB 또는 무선)로 폰을 조작하고, 폰에는 앱을 설치하지 않습니다.

<p align="center">
  <img src="docs/images/demo-x-to-docs.gif" width="280" alt="폰 크롬에서 X 검색 → 글 수집 → 구글 문서 저장 → 폰에서 문서 열기 (2배속)"/>
</p>

<p align="center"><sub>스크립트 한 번 실행: 폰 크롬에서 X 검색 → 화면을 내리며 글 10개 수집 → 구글 문서로 저장 → 폰에서 문서 열기. 실제 25초(위 GIF는 2배속). 갤럭시 A53.</sub></p>

![단계별 화면](docs/images/steps-x-to-docs.png)

## 할 수 있는 것

| 하고 싶은 일 | 명령 / MCP 도구 | 어떻게 |
|---|---|---|
| 화면 읽기 | `read`, `observe --som` | 폰 안에서 도는 보조 프로그램으로 접근성 트리를 읽고 요소마다 `@e1..@eN` 번호를 붙입니다. `--som`은 번호 배지를 그린 스크린샷까지. |
| 찾기 | `find 'label~="배터리"'` | 라벨·역할·ID 선택자로 요소 검색 |
| 말로 찾기 | `locate "파란색 확인 버튼"`, `tap --find "…"` | 로컬 UI-Venus 비전 모델이 설명한 대상을 화면에서 찾습니다. 캔버스·게임·웹뷰처럼 트리가 빈 화면용. |
| 누르기·밀기 | `tap @e7`, `swipe up`, `scroll down --until '…'`, `key enter`, `back`, `home` | 번호·선택자·좌표·설명 중 하나로 대상 지정 |
| 한글 입력 | `type "안녕하세요"`, `fill @e12 "…"` | 클립보드 붙여넣기로 넣고 원래 클립보드를 복원. 입력창이 없으면 `NO_FOCUSED_FIELD`로 실패를 알림 |
| 앱·링크 열기 | `launch com.android.settings`, `launch --uri https://…` | 패키지·액티비티·딥링크 |
| 여러 단계 자동화 | `script --code "…"` | 작업 전체를 JS로 짜서 한 번에 실행(아래 **코드 모드**) |
| 기다리기 | `wait --text "완료"`, `wait-ready` | 조건이 맞을 때까지 폴링 |
| 녹화·로그 | `record start/stop`, `logcat` | 소유자 전용 파일(0600)로 저장 |
| 연결 관리 | `pair-wifi`, `connect keep`, `connect restore` | 무선 페어링, 고정 포트 열기, 끊기면 응답하는 포트로만 재접속 |
| 사람에게 넘기기 | `pause`, `resume`, `wait-auth` | 잠금·지문·결제 화면은 사람에게 넘기고 기다림 |

전체 명령: `agent-galaxy --help` · 설계: [`docs/COMMANDS.md`](docs/COMMANDS.md)

## 코드 모드 — 한 단계씩 부르지 않기

에이전트가 "누르고 → 화면 확인하고 → 다시 누르기"를 반복하면 단계마다 모델 추론 시간이 붙어 느려집니다. agent-galaxy는 **작업 전체를 스크립트 하나로 짜서 한 번에 실행**하는 것을 기본으로 합니다. MCP 서버도 접속한 에이전트에게 "2단계 이상이면 `script` 하나로"라고 안내합니다.

```js
// workflows/youtube-search.js (요약) — 유튜브 검색 → 스크롤 → 영상 열기
if (android.status().locked) throw new Error("LOCKED");
android.openUri("https://www.youtube.com/results?search_query=" + encodeURIComponent(args.query));
for (let i = 0; i < 20; i++) {                       // 결과가 뜰 때까지 트리 폴링
  const r = android.read({ app_only: true });
  if ((r.elements || []).some(e => (e.label || "").includes(args.query))) break;
  android.sleep(300);
}
android.swipe("up");
android.tapFind("광고가 아닌 첫 번째 영상의 썸네일");   // UI-Venus + 위험 버튼 차단
```

```bash
agent-galaxy --allow-control script --code "$(cat workflows/youtube-search.js)" --args '{"query":"Claude Code"}'
```

SDK(`android.*`): `status` `read` `find` `observe` `screenshot` `locate` `tapFind` `tap` `type` `swipe` `scroll` `key` `back` `home` `launch` `openUri` `sleep` `log`, 인자는 `args`.

예제 [`workflows/`](workflows): 유튜브 검색·재생(`youtube-search.js`), X 검색 글 수집(`x-search-latest.js`), X 글 → 구글 문서 저장 → 폰에서 열기(`x_to_docs.py`, 크롬 개발자 도구 연결로 페이지를 직접 읽음).

## 안전장치

- **기본은 읽기 전용.** 조작하려면 `--allow-control`.
- **잠금 화면**: 잠겨 있거나 생체 인증 창이 뜨면 조작을 거부(`AUTH_REQUIRED`). PIN·지문은 절대 대신 넣지 않습니다.
- **위험 버튼**: 송금·결제·삭제·전송·공유·허용·전화 걸기 같은 단어가 붙은 버튼은 승인(`--confirm-risky`) 없이 누르지 않습니다. `--find` 설명과, 실제로 짚은 자리의 라벨 둘 다 검사합니다.
- **금융·인증 앱 차단**, 메신저에서 Enter(=전송) 차단, 통화 중 조작 차단(`IN_CALL`).
- **화면이 바뀌었으면 거부**: 관찰한 뒤 다른 앱이 앞에 오면 옛 `@eN` 번호로는 누르지 않습니다(`STALE_OBSERVATION`).
- `pause`로 사람이 넘겨받고, `resume`은 로컬 터미널에서만. 모든 조작은 감사 로그(`audit`)에 남고 입력한 글자는 가려집니다.

## 설치

필요한 것: Rust(cargo), `adb`(Android platform-tools), 개발자 옵션의 USB 디버깅 또는 무선 디버깅.

```bash
cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy
```

`agent-galaxy`, `agent-galaxy-mcp` 두 실행 파일이 깔립니다.

말로 찾기(Apple Silicon 맥):

```bash
agent-galaxy grounding serve   # 처음 한 번 uvx로 mlx-vlm과 UI-Venus-1.5-2B(6bit)를 받아 127.0.0.1:8391에 띄움
```

다른 서버를 쓰려면 `AGENT_GALAXY_GROUNDING_URL`(OpenAI 호환 `/v1/chat/completions`).

Claude Code에 붙이기:

```bash
claude mcp add -s user agent-galaxy -- agent-galaxy-mcp --allow-control
cp -R skill/agent-galaxy ~/.claude/skills/     # 요청을 연결·보기·손·흐름·안전·진단으로 보내는 라우터 스킬
```

## 빠른 시작

```bash
agent-galaxy doctor --device                       # 점검
agent-galaxy pair-wifi 192.168.0.12:37123 123456   # 무선 디버깅 첫 페어링
agent-galaxy connect keep                          # 고정 포트 5555(재부팅 전까지, 같은 와이파이에 노출)
agent-galaxy --allow-control daemon start &        # 여러 번 조작할 땐 데몬 — 명령이 3~4배 빨라짐
agent-galaxy observe --som -o /tmp/screen.png      # 번호 목록 + 배지 이미지
agent-galaxy --allow-control tap @e7
agent-galaxy --allow-control tap --find "파란색 확인 버튼"
agent-galaxy --allow-control fill @e12 "안녕하세요"
agent-galaxy --allow-control scroll down --until 'label~="휴대전화 정보"'
agent-galaxy pause --reason "내가 할게"; agent-galaxy resume
```

`@e7` 같은 번호를 여러 CLI 호출에 걸쳐 쓰려면 데몬이 떠 있어야 합니다(관찰 결과를 데몬이 들고 있음).

## 실측 (갤럭시 A53 5G · Android 16 / One UI 8.0)

- 실기기 10케이스 10/10(설정 검색·스크롤, 스톱워치, 크롬·Play 스토어 한글 검색, 길게 누르기, 일시정지 차단, 캔버스 버튼 `--find` + 결제 버튼 차단) — `scripts/cases_rust.py`.
- 말로 찾기 12/12, 중앙값 1.23초.
- 명령 지연(데몬 경유, 중앙값): 트리 읽기 0.38초 · 스크린샷 0.59초 · 관찰 1.28초 · 탭 0.63초 · 말로 찾기 1.70초.
- 무선 캡처는 `screencap -j`(JPEG)로 0.5초(PNG 2.4초·원본 4.0초 대비).
- 갤럭시 A35(One UI 8.5) USB 실측 보고: [issue #3](https://github.com/axwith/agent-galaxy/issues/3).

## 라이선스

MIT. `crates/`는 minpeter의 [agent-android](https://github.com/minpeter/agent-android) 0.1.0(MIT)을 바탕으로 이름을 바꾸고 고친 것입니다. 고지는 [`NOTICE.md`](NOTICE.md). UI-Venus 모델은 실행 중에 내려받으며 모델 자체의 라이선스를 따릅니다.

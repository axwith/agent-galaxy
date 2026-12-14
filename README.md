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
| 준비 점검 | `ready` | 잠금·화면·연결·일시정지를 한 번에, 막히면 사람이 할 일 한 줄 |
| 여러 단계 자동화 | `script --file`·`--save`·`--name` | 작업 전체를 JS로 짜서 한 번에 실행·보관함 저장(아래 **코드 모드**) |
| 기다리기 | `wait --text "완료"`, `wait-ready` | 조건이 맞을 때까지 폴링 |
| 녹화·로그 | `record start/stop`, `logcat` | 소유자 전용 파일(0600)로 저장 |
| 연결 관리 | `setup phone`, `connect keep`, `connect restore` | 문답형 연결 안내, 고정 포트, 끊기면 응답하는 포트로만 재접속 |
| 에이전트 연동 | `setup claude\|codex\|antigravity\|all` | 스킬·MCP·코드 모드 훅 설치 |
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

**내장 워크플로** — 실제 갤럭시에서 `verified:true`를 확인한 8개가 실행 파일에 들어 있어 `script --list`에 바로 보이고 `--name`으로 실행됩니다: `youtube-search`, `chrome-search`, `playstore-search`, `open-app`, `settings-battery`, `settings-android-version`, `stopwatch`, `clock-world-list`. 에이전트는 새 작업을 짤 때 가장 비슷한 것을 `script --show <이름>`으로 꺼내 고쳐 씁니다.

**보관함** — `script --file my.js --save my-flow`로 돌리면 결과가 `verified:true`일 때만 `~/.config/agent-galaxy/workflows/`에 저장되고, 이후 `--name`으로 돌릴 때마다 통과·실패 횟수가 목록에 쌓입니다.

예제 [`workflows/`](workflows): 위 8개의 원본과, X 글 → 구글 문서 저장 → 폰에서 열기(`x_to_docs.py`, 크롬 개발자 도구 연결로 페이지를 직접 읽음).

## 안전장치

- **기본은 읽기 전용.** 조작하려면 `--allow-control`.
- **잠금 화면**: 잠겨 있거나 생체 인증 창이 뜨면 조작을 거부(`AUTH_REQUIRED`). PIN·지문은 절대 대신 넣지 않습니다.
- **위험 버튼**: 송금·결제·삭제·전송·공유·허용·전화 걸기 같은 단어가 붙은 버튼은 승인(`--confirm-risky`) 없이 누르지 않습니다. `--find` 설명과, 실제로 짚은 자리의 라벨 둘 다 검사합니다.
- **금융·인증 앱 차단**, 메신저에서 Enter(=전송) 차단, 통화 중 조작 차단(`IN_CALL`).
- **화면이 바뀌었으면 거부**: 관찰한 뒤 다른 앱이 앞에 오면 옛 `@eN` 번호로는 누르지 않습니다(`STALE_OBSERVATION`).
- `pause`로 사람이 넘겨받고, `resume`은 로컬 터미널에서만. `pause --emergency`는 녹화 중지·화면 켜짐 유지 원복까지 한 번에 하는 비상 정지입니다. 모든 조작은 감사 로그(`audit`)에 남고 입력한 글자는 가려집니다.
- **두 번 보내기 방지**: 조작이 "보냈는지 모름"으로 끝나면 화면을 다시 읽기 전까지 다음 조작을 막습니다(`SESSION_TAINTED`).
- **캡처 직후 재확인**: 스크린샷을 찍는 사이 PIN·생체 인증 창이나 보안 창이 뜨면 그 이미지를 버립니다. 입력 직전에는 일시정지 여부를 다시 확인합니다.

## 설치

필요한 것: Rust(cargo), `adb`(Android platform-tools), 갤럭시 등 안드로이드 11 이상 폰.

```bash
# 1) 실행 파일 (agent-galaxy, agent-galaxy-mcp)
cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy

# 2) 쓰는 에이전트에 붙이기 — 스킬·MCP 서버·코드 모드 훅을 한 번에
agent-galaxy setup claude        # Claude Code
agent-galaxy setup codex         # Codex
agent-galaxy setup antigravity   # Antigravity (IDE·CLI의 mcp_config.json에 추가, 기존 항목 유지·백업)
agent-galaxy setup all           # 셋 다
```

`setup`은 PATH·adb를 점검하고, 플러그인을 설치하고, 마지막에 폰 연결 상태를 확인합니다. 무엇을 할지 미리 보려면 `--dry-run`, 폰 단계를 빼려면 `--no-phone`.

에이전트 안에서 직접 설치해도 됩니다.

```text
Claude Code:  /plugin marketplace add axwith/agent-galaxy
              /plugin install agent-galaxy@agent-galaxy
Codex:        codex plugin marketplace add axwith/agent-galaxy
              codex plugin add agent-galaxy@agent-galaxy
```

### 폰 연결 (처음 한 번)

```bash
agent-galaxy setup phone
```

터미널에서 묻는 대로 하면 됩니다: 개발자 옵션 켜기(설정 → 휴대전화 정보 → 소프트웨어 정보 → "빌드 번호" 7번) → USB 디버깅 또는 무선 디버깅 → (무선이면) "페어링 코드로 기기 페어링" 창의 IP:포트와 6자리 코드 입력 → 고정 포트 열기 → 충전 중 화면 켜짐 유지 → 마지막 점검. 각 단계를 맥에서 실제로 확인하고 다음으로 넘어갑니다.

충전기를 꽂아 두세요. 충전 중이 아니면 1~2분 뒤 화면이 꺼지고 잠겨 에이전트가 멈춥니다.

### 말로 찾기 (Apple Silicon 맥, 선택)

```bash
agent-galaxy grounding serve   # 처음 한 번 uvx로 mlx-vlm과 UI-Venus-1.5-2B(6bit)를 받아 127.0.0.1:8391에 띄움
```

다른 서버를 쓰려면 `AGENT_GALAXY_GROUNDING_URL`(OpenAI 호환 `/v1/chat/completions`).

## 빠른 시작

에이전트에게는 그냥 "폰에서 유튜브로 Claude Code 검색해서 첫 영상 열어줘"라고 하면 됩니다. 스킬이 `ready` 점검 → 스크립트 하나로 실행 → `verified` 확인 순서로 처리합니다. 직접 쓸 때:

```bash
agent-galaxy ready                                 # 조작해도 되나? 막히면 사람이 할 일 한 줄
agent-galaxy observe --som -o /tmp/screen.png      # 번호 목록 + 배지 이미지
agent-galaxy --allow-control tap 'text="확인"'      # 탭하면 바뀐 화면을 결과로 돌려줌(--no-wait로 끔)
agent-galaxy --allow-control tap --find "파란색 확인 버튼"
agent-galaxy --allow-control fill @e12 "안녕하세요"   # 입력 전후 값·경고를 결과로 돌려줌
agent-galaxy --allow-control script --file workflows/youtube-search.js --args '{"query":"Claude Code"}'
agent-galaxy script --save yt --file workflows/youtube-search.js   # 보관함(~/.config/agent-galaxy/workflows)에 저장
agent-galaxy connect restore                       # 끊기면 응답하는 포트로만 재접속
agent-galaxy pause --reason "내가 할게"; agent-galaxy resume
```

데몬은 첫 명령에서 자동으로 뜨고(30분 쉬면 종료, 끄기 `AGENT_GALAXY_AUTO_DAEMON=0`), 다른 빌드의 데몬이 떠 있으면 바꿔 띄웁니다.

## 실측 (갤럭시 A53 5G · Android 16 / One UI 8.0)

- 실기기 10케이스 10/10(설정 검색·스크롤, 스톱워치, 크롬·Play 스토어 한글 검색, 길게 누르기, 일시정지 차단, 캔버스 버튼 `--find` + 결제 버튼 차단) — `scripts/cases_rust.py`.
- 말로 찾기 12/12, 중앙값 1.23초.
- 명령 지연(데몬 경유, 중앙값): 트리 읽기 0.38초 · 스크린샷 0.59초 · 관찰 1.28초 · 탭 0.63초 · 말로 찾기 1.70초.
- 무선 캡처는 `screencap -j`(JPEG)로 0.5초(PNG 2.4초·원본 4.0초 대비).
- 관찰(observe)은 캡처와 화면 구조 읽기를 동시에 해 데몬 경유 중앙값 1.389초 → 0.747초(2026-12-09, 7회씩, `docs/bench-speed.md`).
- 갤럭시 A35(One UI 8.5) USB 실측 보고: [issue #3](https://github.com/axwith/agent-galaxy/issues/3).

## 라이선스

MIT ([`LICENSE`](LICENSE), 제3자 고지 [`NOTICE.md`](NOTICE.md)). UI-Venus 모델은 실행 중에 내려받으며 모델 자체의 라이선스를 따릅니다.

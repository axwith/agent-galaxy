# agent-galaxy

AI 에이전트가 ADB로 실제 안드로이드 폰을 읽고 조작하는 Rust CLI·MCP 서버. 실행 파일 하나(약 11MB), 폰에 앱 설치 없음.

- 화면 읽기: 폰 안에서 도는 보조 프로그램으로 접근성 트리를 읽고 `@e1..@eN` 번호를 붙인다(`observe --som`은 번호 배지 이미지까지). 선택자로 찾기(`find 'label~="배터리"'`)도 된다.
- 말로 찾기: 로컬 UI-Venus 모델이 "파란색 확인 버튼"처럼 설명한 대상을 화면에서 찾는다(`locate`, `tap --find`). 캔버스·게임·웹뷰처럼 트리가 비어 있는 화면용. OCR은 쓰지 않는다.
- 한글 입력: 클립보드 붙여넣기 → 접근성 텍스트 설정 순으로 넣고 원래 클립보드를 복원한다. 입력창이 포커스되지 않았으면 `NO_FOCUSED_FIELD`로 실패를 알린다.
- 안전장치: 기본 읽기 전용(`--allow-control`), 금융·지갑·인증 앱 차단, 송금·결제·삭제 같은 위험 단어 승인 요구(`--find` 설명에도 적용), 잠금 화면에서 조작 거부(`wait-auth`), `pause`/`resume`(resume은 터미널 전용), 감사 로그.

- 코드 모드: 여러 단계 작업은 한 단계씩 부르지 않고 JS 워크플로 하나로 짜서 `script`로 한 번에 돌린다(`android.*` SDK — read·tapFind·openUri·swipe 등). 예제 `workflows/` — 유튜브 검색·재생, X 최신 글 수집 → 구글 문서(`x_to_docs.py`). MCP 서버도 접속한 에이전트에게 같은 규칙을 안내한다.

명령 전체: `agent-galaxy --help` · 설계 문서 [`docs/COMMANDS.md`](docs/COMMANDS.md)

## 설치

```bash
# 비공개 저장소: cargo가 시스템 git(GitHub 로그인)을 쓰도록 환경변수를 붙인다
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy
```

`agent-galaxy`, `agent-galaxy-mcp` 두 실행 파일이 깔린다. 여러 번 조작할 땐 `agent-galaxy --allow-control daemon start`를 백그라운드로 띄워 두면 명령이 3~4배 빨라진다.

말로 찾기(Apple Silicon 맥): `agent-galaxy grounding serve` — 처음 한 번 `uvx`로 mlx-vlm과 모델(`mlx-community/UI-Venus-1.5-2B-6bit`)을 받아 `127.0.0.1:8391`에 띄운다. 다른 서버를 쓰려면 `AGENT_GALAXY_GROUNDING_URL`(OpenAI 호환 `/v1/chat/completions`).

Claude Code:

```bash
claude mcp add -s user agent-galaxy -- agent-galaxy-mcp --allow-control
cp -R skill/agent-galaxy ~/.claude/skills/     # 요청을 6갈래로 보내는 라우터 스킬
```

## 쓰기

```bash
agent-galaxy doctor --device                       # 점검
agent-galaxy pair-wifi 192.168.0.12:37123 123456   # 무선 디버깅 첫 페어링
agent-galaxy connect keep                          # 고정 포트 5555 열기(재부팅 전까지, 같은 와이파이에 노출)
agent-galaxy connect restore                       # 끊기면: 저장된 주소 중 응답하는 포트에만 재접속
agent-galaxy observe --som -o /tmp/screen.png      # 번호 목록 + 배지 이미지
agent-galaxy locate "설정 검색 버튼"                  # 말로 위치 찾기 (읽기 전용)
agent-galaxy --allow-control tap @e7
agent-galaxy --allow-control tap --find "파란색 확인 버튼"
agent-galaxy --allow-control fill @e12 "안녕하세요"
agent-galaxy --allow-control scroll down --until 'label~="휴대전화 정보"'
agent-galaxy --allow-control launch com.android.settings
agent-galaxy pause "내가 할게"; agent-galaxy resume
agent-galaxy policy; agent-galaxy audit --tail 20
```

## 실측 (2026-12-07, 갤럭시 A53 5G · Android 16 / One UI 8.0 · 무선 ADB)

`python3 scripts/cases_rust.py ./target/release/agent-galaxy out.json` — 실기기 10케이스 + 말로 찾기 정확도(데몬 자동 기동).

- 10케이스 10/10 통과(설정 배터리·한글 검색·스크롤로 Android 버전, 스톱워치, Chrome 주소·한글 검색, Play 스토어 한글 검색, 길게 누르기 메뉴, 일시정지 차단, 캔버스 버튼 `tap --find` + 결제 버튼 차단). 케이스당 4.5~17.6초, 전체 201초.
- 말로 찾기 12/12(정답 = 라벨을 품은 가장 작은 클릭 가능 요소), 중앙값 1.23초.
- 명령별 지연(데몬 경유, 3회 중앙값): 트리 읽기 0.38초 · 스크린샷 0.59초 · 관찰 1.28초 · 탭 0.63초 · 말로 찾기 1.70초. 데몬 없이: 1.92 · 0.70 · 2.72 · 0.66 · 4.19초.

속도 개선: `screencap -j`(JPEG) 캡처(무선에서 PNG 2.4초·원본 4.0초 → 0.5초), 캡처 준비 호출 병렬화, 픽셀 좌표 탭의 화면 크기 조회 생략, `locate`의 모델 추론과 트리 읽기 병렬화, 데몬이 떠 있으면 CLI가 자동으로 데몬 경유(보조 프로그램이 연결을 하나만 받아 새 프로세스마다 1~2초 재기동하던 비용 제거).

실기기에서 찾아 고친 문제(원본 대비): 무선에서 같은 폰이 두 번 잡혀 `MULTIPLE_DEVICES`로 멈춤, 입력창 없이 붙여넣기해도 성공으로 보고, 열린 키보드 위 스와이프가 글자로 입력됨, 잠금 화면 뒤에서 앱 실행, 데몬 없이 `pause`가 다음 CLI 호출에 안 먹힘(이제 런타임 폴더 파일로 유지), 삼성 시계의 시작 버튼처럼 보조 프로그램 트리에 빠지는 버튼(→ `tap --find`).

안전장치 추가(PR #1 아이디어): One UI 8.5 잠금 화면 신호, 통화 중 조작 차단(`IN_CALL`), 관찰 뒤 앞 앱이 바뀌면 `@eN` 거부(`STALE_OBSERVATION`), 전송·보내기·공유·허용·전화 걸기 등 위험 단어 + 오탐 예외("허용 안 함", "자유 게시판", "Calendar").

## 아직 안 한 것

- UI-Venus는 대상이 화면에 없어도 좌표를 돌려준다. 결과의 `element`를 보고 확인한다.
- `@e4` 같은 관찰 번호는 데몬이 떠 있을 때만 다른 CLI 호출에서 쓸 수 있다(관찰 결과가 프로세스 메모리에 있음). 데몬 없이 한 번씩 부를 땐 선택자·좌표·`--find`를 쓴다.
- 관찰 목록에서 클릭 가능한 행(row)의 라벨이 비고 글자가 자식에만 있는 경우가 있다(`locate`는 채워 줌).
- 잠금 화면 차단: 갤럭시 A53(One UI 8, 무선)에서 실측 통과(2026-12-08). USB·One UI 8.5는 A35 실측 보고(issue #3) 기준.

## 기여

콜라보레이터는 읽기 권한이다. 포크해서 PR을 보내 주세요. main에는 직접 push할 수 없다.

```bash
gh repo fork axwith/agent-galaxy --clone && cd agent-galaxy
git checkout -b fix/<주제>
cargo test --workspace && cargo build --release
gh pr create --repo axwith/agent-galaxy
```

이전 Python 구현은 `legacy-python/`에 참고용으로 남아 있다.

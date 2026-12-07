# agent-galaxy

AI 에이전트가 ADB로 실제 안드로이드 폰(또는 에뮬레이터)을 읽고 조작하는 CLI·MCP 서버.

- 화면 인식: uiautomator 접근성 트리로 `@e1..@eN`(배지 `0001..`) 번호를 붙이고, 트리가 못 보는 버튼 자리는 OmniParser 아이콘 박스로 채운다. OCR은 쓰지 않는다.
- 말로 찾기: 로컬 UI-Venus(MLX)가 "파란색 확인 버튼"처럼 설명한 대상을 화면에서 찾는다(`locate`, `tap --find`). 캔버스·게임·웹뷰처럼 트리가 비어 있는 화면용.
- 안전장치: 기본 읽기 전용(`--allow-control` 필요), 결제·금융 앱 차단, "결제하기" 같은 위험 라벨 승인 요구(말로 찾은 대상에도 적용), 잠금 화면에서 조작 거부(`wait-auth`로 사람에게 넘김), `pause`/`resume` 사람 개입, 감사 로그(입력 문자 가림).
- 한글 입력: agent-device의 헤드리스 IME 보조 APK를 설치하면 유니코드·이모지 입력.

명령 전체 설계(있는 것·예정): [`docs/COMMANDS.md`](docs/COMMANDS.md)

## 설치

```bash
uv tool install "agent-galaxy[vision,grounding,mcp] @ git+https://github.com/axwith/agent-galaxy"
```

`grounding`(UI-Venus)은 Apple Silicon 맥 전용이다. 첫 `locate` 때 모델(`mlx-community/UI-Venus-1.5-2B-6bit`)을 내려받는다.

개발용:

```bash
uv venv -p 3.12 .venv && uv pip install -p .venv/bin/python -e '.[vision,grounding,mcp,dev]'
```

빠른 트리·무빌드 한글 입력(선택, `fast` extra):

```bash
uv tool install "agent-galaxy[vision,grounding,mcp,fast] @ git+https://github.com/axwith/agent-galaxy"
```

`uiautomator2`가 깔려 있으면 기본(`--backend auto`)으로 폰에 상주 서버를 띄워 트리를 읽고(약 0.1초), 한글·이모지를 접근성 `ACTION_SET_TEXT`로 넣은 뒤 새 트리로 다시 읽어 `verified`로 알려 준다. 키보드를 바꾸지 않고 IME APK도 필요 없다. 없거나 연결이 안 되면 기존 `uiautomator dump`·IME 보조 APK 경로로 그대로 돌아간다. `--backend adb|u2` 또는 `AGENT_GALAXY_BACKEND`로 고정할 수 있다. 상주 서버가 떠 있으면 맨 `uiautomator dump`는 죽으므로(`Killed`) 다른 도구가 맨 덤프를 써야 하면 `agent-galaxy release`로 내린다.

`fast` 없이 쓸 때 한글 입력용 IME 보조 APK(한 번만):

```bash
git clone --depth 1 https://github.com/callstack/agent-device /tmp/ad-build
cd /tmp/ad-build && AGENT_DEVICE_ANDROID_HELPER=ime AGENT_DEVICE_ANDROID_BUILD_TOOLS=36.0.0 \
  sh ./scripts/build-android-helper.sh 0.21.47-dev out      # ANDROID_HOME, JDK 필요
agent-galaxy --allow-control setup-ime --apk out/agent-device-android-ime-helper-0.21.47-dev.apk
```

Claude Code에서 말로 쓰려면 라우터 스킬을 복사한다: `cp -R skill/agent-galaxy ~/.claude/skills/`

## 쓰기

```bash
agent-galaxy devices
agent-galaxy observe --som                          # 번호 목록 + 번호 붙인 PNG
agent-galaxy locate "설정 검색 버튼"                  # 말로 위치 찾기 (읽기 전용)
agent-galaxy observe --mode tree --backend u2       # 트리만, uiautomator2로 빠르게
agent-galaxy --allow-control tap 0004 --observe-after
agent-galaxy --allow-control tap --find "파란색 확인 버튼"
agent-galaxy --allow-control type "안녕하세요" --into 0007
agent-galaxy --allow-control swipe up
agent-galaxy --allow-control key back
agent-galaxy pause "내가 할게"; agent-galaxy resume
```

MCP(Claude Code 등): `claude mcp add -s user agent-galaxy -- agent-galaxy-mcp --allow-control`

## 실측 (2026-12-07)

실기기: 갤럭시 A53 5G (SM-A536N, Android 16 / One UI 8.0), 무선 ADB. 보조: API 35 에뮬레이터.

능력 시험 10케이스 (`scripts/cases_a53.py`) — 10/10 통과:

1. 설정 → 배터리 화면 진입, 잔량(%) 읽기
2. 설정 검색에 한글 "밝기" 입력 → 결과 확인
3. 스크롤로 휴대전화 정보 → 소프트웨어 정보 → One UI·Android 버전 읽기
4. 시계 스톱워치 시작 → 3초 뒤 중지 → 경과 시간 읽기 → 초기화
5. Chrome 주소창에 `example.com` 입력 → 페이지 확인
6. Chrome 한글 검색 → 결과 확인
7. Play 스토어 한글 "계산기" 검색 → 결과 확인 (설치 안 함)
8. 홈 화면 아이콘 길게 누르기 → 메뉴 확인 → 닫기
9. 사람 개입: `pause` 중 탭 거부 → `resume` 후 탭 성공
10. 캔버스로 그린 버튼(트리에 없음)을 `tap --find "파란색 확인 버튼"`으로 탭 + "결제하기 버튼"은 승인 요구로 차단

UI-Venus 정확도 (`scripts/grounding_eval.py`, 정답 = 접근성 트리 박스): 설정·시계·홈·Play 스토어 화면 17문항 중 16개 적중(94.1%), 웜 중앙값 0.89초. 빗나간 1개는 탭 아이콘을 짚었고 정답 박스가 아래 글자만 감싸고 있었다.

관찰 1회 약 4.0~4.4초 — 캡처 약 0.6초, 트리 약 2.9~3.1초(병목). `pytest` 18건, MCP stdio 스모크 통과.

### 갤럭시 A35 USB (2026-12-07)

실기기: 갤럭시 A35 5G (SM-A356N, Android 16 / One UI 8.5), USB 연결. 화면: 설정 첫 화면.

| | adb (`uiautomator dump`) | u2 (`--backend u2`) |
|---|---|---|
| 트리 덤프만 (같은 프로세스 3~5회) | 2,346~2,408ms (중앙 2,406) | 81~148ms (중앙 116) |
| `observe --mode tree`의 `tree_ms` (덤프 + 화면 변화 확인 캡처) | 2,761~2,818ms | 498~518ms |
| `observe --mode tree` 전체 | 3.57~3.76초 | 1.46~1.50초 (상주 서버 첫 기동 때 2.29초) |
| 찾은 요소 | 11개 | 11개 (같은 라벨·같은 순서) |

- 상주 서버 첫 기동 + 연결 0.9초, 이후 CLI 호출은 기동 없이 바로 붙음.
- 한글 입력: IME 보조 APK가 없는 상태에서 설정 검색창에 `type "소프트웨어 정보" --into <ref>` → `method: u2_set_text`, `verified: true`, 검색 결과 "소프트웨어 정보" 1건. 키보드(삼성 키보드)는 그대로. 이모지 섞인 글(`한글 입력 시험 🙂`)도 `verified: true`, 탭부터 입력·확인까지 약 1.5초.
- 상주 서버가 떠 있을 때 맨 `uiautomator dump`는 `Killed` → `agent-galaxy release` 후 다시 됨을 확인.

실기기에서 찾아 고친 문제: 잠금 화면 뒤 앱 실행, 화면 전환 중 스크린샷·트리 불일치, 무선 연결 시 같은 폰 이중 등록, Android 16 IME 바인딩 판정, 열린 키보드 위 스와이프가 글자 입력으로 들어감.

## 아직 안 한 것

- UI-Venus는 대상이 화면에 없어도 좌표를 돌려준다. 결과의 `element`를 보고 확인해야 한다.
- 트리 3초 병목: 선택 설치(`fast`)인 uiautomator2 백엔드로 해결(A35 USB 2.4초 → 0.12초). 기본 설치(adb 경로)는 그대로 약 2.4~3초.
- 전화 수신·알림 배너 가드 미구현.
- USB 연결: 갤럭시 A35에서 확인(위 실측). 다른 기종 USB는 미시험.

## 기여

콜라보레이터는 읽기 권한이다. 저장소를 포크해서 브랜치를 만들고 PR을 보내 주세요. main에는 직접 push할 수 없다.

```bash
gh repo fork axwith/agent-galaxy --clone && cd agent-galaxy
git checkout -b fix/<주제>
# 수정 → .venv/bin/python -m pytest -q
gh pr create --repo axwith/agent-galaxy
```

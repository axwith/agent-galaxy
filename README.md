# agent-galaxy

AI 에이전트가 ADB로 실제 안드로이드 폰(또는 에뮬레이터)을 읽고 조작하는 CLI·MCP 서버.

- 화면 인식: uiautomator 접근성 트리 + 비전(RapidOCR 한국어 + OmniParser 아이콘)을 합쳐 `@e1..@eN`(배지 `0001..`)으로 번호를 붙인다. 트리가 못 보는 캔버스·게임·웹뷰 요소는 비전이 채운다.
- 안전장치: 기본 읽기 전용(`--allow-control` 필요), 결제·금융 앱 차단, "결제하기" 같은 위험 라벨 승인 요구, 잠금 화면에서 조작 거부(`wait-auth`로 사람에게 넘김), `pause`/`resume` 사람 개입, 감사 로그(입력 문자 가림).
- 한글 입력: agent-device의 헤드리스 IME 보조 APK를 설치하면 유니코드·이모지 입력.

## 설치

```bash
uv tool install "agent-galaxy[vision,mcp] @ git+https://github.com/fivetaku/agent-galaxy"
```

개발용:

```bash
uv venv -p 3.12 .venv && uv pip install -p .venv/bin/python -e '.[vision,mcp,dev]'
```

한글 입력용 IME 보조 APK(한 번만):

```bash
git clone --depth 1 https://github.com/callstack/agent-device /tmp/ad-build
cd /tmp/ad-build && AGENT_DEVICE_ANDROID_HELPER=ime AGENT_DEVICE_ANDROID_BUILD_TOOLS=36.0.0 \
  sh ./scripts/build-android-helper.sh 0.21.47-dev out      # ANDROID_HOME, JDK 필요
agent-galaxy --allow-control setup-ime --apk out/agent-device-android-ime-helper-0.21.47-dev.apk
```

## 쓰기

```bash
agent-galaxy devices
agent-galaxy observe --som                 # 번호 목록 + 번호 붙인 PNG
agent-galaxy --allow-control tap 0004 --observe-after
agent-galaxy --allow-control type "안녕하세요" --into 0007
agent-galaxy --allow-control swipe up
agent-galaxy --allow-control key back
agent-galaxy pause "내가 할게"; agent-galaxy resume
```

MCP(Claude Code 등): `claude mcp add agent-galaxy -- /path/.venv/bin/agent-galaxy-mcp --allow-control`

## 실측 (2026-12-07)

실기기: 갤럭시 A53 5G (SM-A536N, Android 16 / One UI 8.0), 무선 ADB. 보조: API 35 에뮬레이터.

능력 시험 10케이스 (`scripts/cases_a53.py`) — 최종 10/10 통과:

1. 설정 → 배터리 화면 진입, 잔량(%) 읽기
2. 설정 검색에 한글 "밝기" 입력 → 결과 확인
3. 스크롤로 휴대전화 정보 → 소프트웨어 정보 → One UI·Android 버전 읽기
4. 시계 스톱워치 시작 → 3초 뒤 중지 → 경과 시간 읽기(3.51초) → 초기화
5. Chrome 주소창에 `example.com` 입력 → 페이지 확인
6. Chrome 한글 검색 → 결과 확인
7. Play 스토어 한글 "계산기" 검색 → 결과 확인 (설치 안 함)
8. 홈 화면 아이콘 길게 누르기 → 메뉴 확인 → 닫기
9. 사람 개입: `pause` 중 탭 거부 → `resume` 후 탭 성공
10. 캔버스로 그린 버튼(트리에 없음)을 비전으로 탭 + "결제하기" 라벨은 승인 요구로 차단

앱 6개 측정(설정·시계·Chrome·YouTube·지도·게임 런처): 트리가 놓치고 비전만 찾은 요소가 앱마다 1~8개(웹 콘텐츠, 하단 내비 버튼 등).

관찰 1회 4.5~5.5초 — 캡처 약 0.6초, 트리 약 3.1초(병목), 비전 약 0.2~0.4초(모델 캐시 후). `pytest` 12건, MCP stdio 스모크 통과.

실기기에서 찾아 고친 문제: 잠금 화면 뒤 앱 실행, 화면 전환 중 스크린샷·트리 불일치, 무선 연결 시 같은 폰 이중 등록, Android 16 IME 바인딩 판정, 열린 키보드 위 스와이프가 글자 입력으로 들어감.

## 아직 안 한 것

- 트리 3초 병목: 스냅샷 보조 APK로 교체하면 줄어들 것으로 예상, 미구현.
- 전화 수신·알림 배너 가드 미구현.
- 중국어 등 한국어 외 문자는 OCR 라벨이 부정확(한국어 인식 모델).
- 비전이 글자 없는 원형 아이콘을 놓치는 경우가 있음(OmniParser 임계값 0.13).
- USB 연결은 미시험(무선 ADB와 에뮬레이터만 확인).

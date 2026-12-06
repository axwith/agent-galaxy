# agent-android (lab)

AI 에이전트가 ADB로 실제 안드로이드 폰(또는 에뮬레이터)을 읽고 조작하는 CLI·MCP 서버. 내부 실험판.

- 화면 인식: uiautomator 접근성 트리 + 비전(RapidOCR 한국어 + OmniParser 아이콘)을 합쳐 `@e1..@eN`(배지 `0001..`)으로 번호를 붙인다. 트리가 못 보는 캔버스·게임·웹뷰 요소는 비전이 채운다.
- 안전장치: 기본 읽기 전용(`--allow-control` 필요), 결제·금융 앱 차단, "결제하기" 같은 위험 라벨 승인 요구, 잠금 화면에서 조작 거부(`wait-auth`로 사람에게 넘김), `pause`/`resume` 사람 개입, 감사 로그(입력 문자 가림).
- 한글 입력: agent-device의 헤드리스 IME 보조 APK를 설치하면 유니코드·이모지 입력.

출처: 비전·정책 구조는 minpeter/agent-iphone-experiments(MIT, 비공개 협업 — 외부 공개 금지), 안드로이드 보조 APK는 callstack/agent-device(MIT). `NOTICE.md` 참고.

## 설치

```bash
uv venv -p 3.12 .venv && uv pip install -p .venv/bin/python -e '.[vision,mcp,dev]'
```

한글 입력용 IME 보조 APK(한 번만):

```bash
git clone --depth 1 https://github.com/callstack/agent-device /tmp/ad-build
cd /tmp/ad-build && AGENT_DEVICE_ANDROID_HELPER=ime AGENT_DEVICE_ANDROID_BUILD_TOOLS=36.0.0 \
  sh ./scripts/build-android-helper.sh 0.21.47-dev out      # ANDROID_HOME, JDK 필요
agent-android --allow-control setup-ime --apk out/agent-device-android-ime-helper-0.21.47-dev.apk
```

## 쓰기

```bash
agent-android devices
agent-android observe --som                 # 번호 목록 + 번호 붙인 PNG
agent-android --allow-control tap 0004 --observe-after
agent-android --allow-control type "안녕하세요" --into 0007
agent-android --allow-control swipe up
agent-android --allow-control key back
agent-android pause "내가 할게"; agent-android resume
```

MCP(Claude Code 등): `claude mcp add agent-android -- /path/.venv/bin/agent-android-mcp --allow-control`

## 실측 (2026-12-07, M1 Ultra + API 35 에뮬레이터)

- 캔버스로 그린 버튼 4개: 트리 0개, 트리+비전 4개(한국어 라벨 정확), 탭 동작 확인.
- 관찰 시간: 캡처 0.2~0.9초, 트리 약 2.0초(uiautomator 고정 대기 — 병목), 비전 약 0.4초(모델 캐시 후).
- `pytest` 12건, MCP stdio 스모크(도구 9개, 관찰 텍스트+이미지, 읽기 전용 탭 거절).

## 아직 안 한 것

- 실기기(USB·무선 ADB) 시험 — 에뮬레이터만 확인.
- 트리 2초 병목: agent-device snapshot-helper APK(청크 프로토콜)로 교체하면 줄어들 것으로 예상, 미구현.
- 전화 수신·알림 배너 가드(agent-iphone guards.py 대응) 미이식.
- 비전이 글자 없는 원형 아이콘 1개를 놓침(OmniParser 임계값 0.13).

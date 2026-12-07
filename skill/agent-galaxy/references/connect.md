# connect — 연결

1. `agent-galaxy status --json` → 기기가 잡히면 끝.
2. 없으면 `agent-galaxy connect` (페어링된 폰을 mDNS로 다시 찾음. 무선 디버깅 포트는 재부팅·토글마다 바뀐다).
3. 그래도 없으면 오너에게 하나만 요청: "폰 화면 켜고 개발자 옵션 → 무선 디버깅 켜 주세요."
4. 새 폰이면 "페어링 코드로 기기 페어링" 화면의 6자리 코드와 IP:포트를 받아 `adb pair <ip:port> <code>` → `agent-galaxy connect`.
5. 한글 입력이 처음이면 IME 보조 APK 설치: `agent-galaxy --allow-control setup-ime --apk <apk>`.
6. 오래 쓸 거면 충전 중 화면 켜짐 유지: `adb shell svc power stayon true` (끄기 `false`).

같은 폰이 IP와 mDNS 이름으로 두 번 보여도 정상 — 도구가 하나로 묶는다.

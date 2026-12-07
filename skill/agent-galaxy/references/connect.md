# connect — 연결

1. `agent-galaxy status` → 기기가 잡히면 끝. 같은 폰이 IP와 mDNS 이름으로 두 번 보여도 도구가 하나로 묶는다.
2. 없으면 `agent-galaxy connect list` → 저장된 무선 기기를 다시 붙인다 (무선 디버깅 포트는 재부팅·토글마다 바뀐다).
3. 그래도 없으면 오너에게 하나만 요청: "폰 화면 켜고 개발자 옵션 → 무선 디버깅 켜 주세요."
4. 새 폰: "페어링 코드로 기기 페어링" 화면의 6자리 코드와 IP:포트를 받아 `agent-galaxy pair-wifi <ip:port> <code>`.
5. 전체 점검: `agent-galaxy doctor --device` (adb·scrcpy·보조 프로그램·잠금·FLAG_SECURE까지).
6. 오래 쓸 거면 충전 중 화면 켜짐 유지: `agent-galaxy --allow-control stay-awake on` (끄기 `off`, 확인 `stay-awake`).
7. 말로 찾기(`locate`, `--find`)를 쓸 거면 모델 서버: `agent-galaxy grounding serve` (상태 `grounding`, 끄기 `grounding stop`).

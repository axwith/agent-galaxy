# connect — 연결

1. `agent-galaxy status` → 기기가 잡히면 끝. 같은 폰이 IP와 mDNS 이름으로 두 번 보여도 도구가 하나로 묶는다.
   - 여러 번 조작할 거면 먼저 데몬: `agent-galaxy --allow-control daemon start` (백그라운드로 실행). 데몬이 떠 있으면 CLI가 자동으로 붙어 트리 읽기 2초→0.4초, 관찰 5초→1.3초, 말로 찾기 6.7초→1.7초. 끄기 `daemon stop`. `@e4` 번호를 다른 CLI 호출에서 쓰려면 데몬이 필요하다.
2. 없으면 `agent-galaxy connect restore` → 저장된 주소 중 실제로 응답하는 포트에만 다시 붙는다(응답 없는 주소는 `not_listening`으로 알려 줌).
   - 연결된 김에 고정 포트: `agent-galaxy connect keep` (기본 5555). 무선 디버깅 포트는 토글마다 바뀌지만 이 포트는 재부팅 전까지 유지돼 `restore`가 0.7초 안에 붙는다. 대가: 같은 와이파이에 포트가 열림, 재부팅하면 사라짐(삼성 순정은 영구 설정 불가).
3. 그래도 없으면 오너에게 하나만 요청: "폰 화면 켜고 개발자 옵션 → 무선 디버깅 켜 주세요."
4. 새 폰: "페어링 코드로 기기 페어링" 화면의 6자리 코드와 IP:포트를 받아 `agent-galaxy pair-wifi <ip:port> <code>`.
5. 전체 점검: `agent-galaxy doctor --device` (adb·scrcpy·보조 프로그램·잠금·FLAG_SECURE까지).
6. 오래 쓸 거면 충전 중 화면 켜짐 유지: `agent-galaxy --allow-control stay-awake on` (끄기 `off`, 확인 `stay-awake`).
7. 말로 찾기(`locate`, `--find`)를 쓸 거면 모델 서버: `agent-galaxy grounding serve` (상태 `grounding`, 끄기 `grounding stop`).

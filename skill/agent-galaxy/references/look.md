# look — 보기 (읽기 전용)

- 화면 이해: `agent-galaxy observe --som` → 번호 목록 + `_som.png`를 Read로 확인. 번호는 마지막 observe 기준.
- 위치만 필요: `agent-galaxy locate "검색 버튼"` (UI-Venus). 대상이 화면에 없어도 좌표를 돌려주니, 결과의 `element`가 비었거나 엉뚱하면 observe로 다시 확인한다.
- 글자 읽기: 트리 라벨(observe 목록)을 먼저 본다. OCR은 없다. 트리에 없는 글자는 `_som.png`를 직접 보고 읽는다.
- 화면이 움직이는 중이면 `agent-galaxy wait-stable` 뒤 observe.
- notes에 `DEVICE LOCKED or SCREEN OFF`가 있으면 그 캡처는 앱이 아니다 → safety.

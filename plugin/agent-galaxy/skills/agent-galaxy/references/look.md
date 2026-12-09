# look — 보기 (읽기 전용)

- 화면 이해: `agent-galaxy observe --som -o /tmp/g.png` → `@e1..` 목록 + 번호 붙은 이미지를 Read로 확인. 번호는 마지막 observe 기준.
- 트리만 빠르게: `agent-galaxy read --interactive` · 조건 검색: `agent-galaxy find 'label~="배터리"'`.
- 말로 위치 찾기: `agent-galaxy locate "설정 검색 버튼"` (UI-Venus, 웜 약 1.2초). 대상이 화면에 없어도 좌표를 돌려주니 결과의 `element`가 비었거나 엉뚱하면 observe로 다시 확인한다.
- 글자 읽기: OCR은 쓰지 않는다. 트리 라벨을 먼저 보고, 트리에 없는 글자는 SoM 이미지를 직접 본다.
- 화면이 움직이면 `agent-galaxy wait --timeout 5` 또는 `observe --wait-stable`.
- `capture_blocked`/`flag_secure`가 true면 그 화면은 캡처가 막힌 앱이다(은행 등) → safety.

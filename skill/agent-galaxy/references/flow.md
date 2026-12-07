# flow — 여러 단계

- 단계마다 observe → 행동 → observe로 확인. 기대한 화면이 아니면 멈추고 다시 본다(추측으로 연속 탭 금지).
- 반복 검증은 시험 케이스로: `~/agent-galaxy/scripts/cases_a53.py <out.json> [C01 ...]` (10케이스, 무해 동작만).
- 정확도 측정: `scripts/grounding_eval.py <out.json>` (UI-Venus가 트리 정답 박스 안을 짚는 비율).
- 계획된 명령(➕ `batch`, `scroll --until`, `fill`)이 나오기 전까지는 위 단계 반복으로 대신한다.

# flow — 여러 단계

- 단계마다 observe → 행동 → observe로 확인. 기대한 화면이 아니면 멈추고 다시 본다(추측으로 연속 탭 금지).
- 정해진 단계 묶음: `agent-galaxy --allow-control batch steps.json` (한 단계라도 결과가 불확실하면 멈춘다).
- 조건 대기: `agent-galaxy wait --text "완료" --timeout 15` · 사라질 때까지 `--gone-text`.
- 스크립트: `agent-galaxy script --name <이름>` 또는 `--code '<js>'` (QuickJS, `android.*` SDK, 목록 `--list`).
- 실기기 회귀 시험: `~/agent-galaxy/scripts/cases_a53.py <out.json>` (10케이스), 말로 찾기 정확도 `scripts/grounding_eval.py`.

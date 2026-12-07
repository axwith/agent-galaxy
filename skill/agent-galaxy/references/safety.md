# safety — 안전·개입

- 오너가 "내가 쓸게": `agent-galaxy pause "이유"` → 끝나면 오너가 `agent-galaxy resume` (에이전트가 스스로 resume하지 않는다).
- 잠금·지문·PIN: `agent-galaxy wait-auth --timeout 120`. 절대 대신 입력하지 않는다.
- `APPROVAL_REQUIRED`(위험 라벨: 결제하기·송금·이체·삭제 등) / `BLOCKED_SENSITIVE_APP`(금융 앱): 멈추고 오너에게 그대로 보고. 오너가 명시적으로 승인한 경우에만 `--confirm-risky`.
- 감사 로그: `$AGENT_GALAXY_STATE_DIR/audit.jsonl` (입력 글자는 가려짐).

# safety — 안전·개입

- 사람이 "내가 쓸게": `agent-galaxy pause "이유"` → 끝나면 사람이 직접 `agent-galaxy resume` (MCP에는 resume이 없다. 에이전트가 스스로 풀지 않는다).
- 잠금·지문·PIN (`AUTH_REQUIRED`): `agent-galaxy wait-auth`. 절대 대신 입력하지 않는다.
- `APPROVAL_REQUIRED`(위험 단어: 송금·이체·결제·구매·삭제·초기화 등, `--find` 설명에도 적용) / `BLOCKED_SENSITIVE_APP`(금융·지갑·인증 앱): 멈추고 사람에게 그대로 보고. 명시적 승인 원문이 있을 때만 `--confirm-risky`.
- 현재 정책 보기: `agent-galaxy policy` · 최근 기록: `agent-galaxy audit --tail 20` (입력 글자는 가려짐).
- 범위 고정: `--lock-package com.android.settings`면 다른 앱에서는 OUT_OF_SCOPE_APP으로 멈춘다.

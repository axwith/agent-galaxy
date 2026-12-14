# safety — 안전·개입

- 사람이 "내가 쓸게": `agent-galaxy pause "이유"` → 끝나면 사람이 직접 `agent-galaxy resume` (MCP에는 resume이 없다. 에이전트가 스스로 풀지 않는다).
- 잠금·지문·PIN (`AUTH_REQUIRED`): `agent-galaxy wait-auth`. 절대 대신 입력하지 않는다.
- `APPROVAL_REQUIRED`(위험 단어: 송금·이체·결제·구매·삭제·초기화 등, `--find` 설명에도 적용) / `BLOCKED_SENSITIVE_APP`(금융·지갑·인증 앱): 멈추고 사람에게 그대로 보고. 명시적 승인 원문이 있을 때만 `--confirm-risky`.
- 현재 정책 보기: `agent-galaxy policy` · 최근 기록: `agent-galaxy audit --tail 20` (입력 글자는 가려짐).
- 범위 고정: `--lock-package com.android.settings`면 다른 앱에서는 OUT_OF_SCOPE_APP으로 멈춘다.
- 비상 정지: `agent-galaxy pause --emergency --reason "이유"` (MCP `pause` + `emergency:true`). 조작 차단 + 화면 녹화 중지 + 화면 켜짐 유지 설정 원복을 한 번에 하고, 사람이 `resume`한 뒤에도 화면을 새로 읽기 전에는 조작이 막힌다.
- `SESSION_TAINTED`: 바로 전 조작이 "보냈는지 모름(Unknown)"으로 끝났다. 같은 조작을 다시 보내면 두 번 들어갈 수 있으니 **먼저 `read`나 `observe`로 화면을 보고** 이미 됐는지 확인한 뒤 다음 조작을 한다(읽으면 잠금이 풀린다).
- `STALE_OBSERVATION`(좌표): `locate` 결과의 `observation_id`를 좌표 탭에 붙이면(`tap X Y --observation-id <id>`), 그 사이 다른 앱이 앞에 오거나 화면을 다시 관찰한 경우 누르지 않는다. 다시 `locate`한다.
- 스크린샷은 찍은 직후에 보안 창·PIN/생체 인증 창이 새로 떴는지 다시 확인하고, 떴으면 이미지를 버린다(`capture_format: blocked_post_capture`). 입력 직전에도 일시정지 상태를 한 번 더 확인해, 그 사이 사람이 멈췄으면 보내지 않는다.

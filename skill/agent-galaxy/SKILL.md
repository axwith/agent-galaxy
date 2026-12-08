---
name: agent-galaxy
description: 오너의 안드로이드 폰(갤럭시 A53, 무선 ADB)을 보고·누르고·입력할 때 쓰는 라우터. "폰에서 ~ 해줘", "폰 화면 봐줘", "안드로이드로 ~ 열어", "폰 연결 안 돼", "폰 잠깐 내가 쓸게" 같은 요청을 연결·보기·손·흐름·안전·진단 6갈래로 보낸다. MCP 도구 android_* 또는 Rust CLI agent-galaxy.
---

# agent-galaxy 라우터 (Rust CLI v0.3)

요청을 아래 표로 한 갈래에 보내고, 그 갈래의 references 파일 하나만 읽는다. 여러 갈래가 섞이면 순서대로: connect → look → do → (flow) → 마무리 look.

| 요청 신호 | 갈래 | 읽을 파일 |
|---|---|---|
| 기기 없음·연결 끊김·재부팅 뒤·"폰 연결해" | connect | references/connect.md |
| "화면 봐줘", "뭐 떠 있어", "~ 어디 있어", "읽어줘" | look | references/look.md |
| 열기·누르기·입력·스크롤·뒤로 | do | references/do.md |
| 여러 단계 작업(2단계 이상) — 코드 모드 워크플로로 한 번에 | flow | references/flow.md |
| "내가 쓸게", "멈춰", 잠금·지문·결제·송금·삭제 | safety | references/safety.md |
| 느림·실패 원인·로그·녹화 | debug | references/debug.md |

항상 지키는 것
- 단계가 2개 이상이면 한 단계씩 명령하지 말고 flow(코드 모드 워크플로)로 짜서 한 번에 돌린다.
- 시작 전 `agent-galaxy status` 한 번. `locked: true`면 safety로.
- 대상 지정 우선순위: 관찰 번호 `@e4` > 선택자 `'text="확인"'` > 좌표 `x y` > `--find "설명"`(UI-Venus). 트리에 없을 때만 `--find`.
- 결제·송금·메시지 발송·삭제·계정 변경·약관 동의는 오너 확인 뒤에만. `--confirm-risky`는 오너 승인 원문이 있을 때만.
- 카카오톡·갤러리·내 파일 등 개인 화면은 목적 없이 열지 않는다.

명령 전체: `agent-galaxy --help`, 설계 문서 ~/agent-galaxy/docs/COMMANDS.md.

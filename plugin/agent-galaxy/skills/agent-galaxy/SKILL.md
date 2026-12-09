---
name: agent-galaxy
description: 연결된 안드로이드 폰(갤럭시 등, USB·무선 ADB)을 보고·찾고·누르고·입력하는 작업의 라우터. "폰에서 ~ 해줘", "폰 화면 봐줘", "안드로이드로 ~ 열어", "폰 연결해줘", "폰 연결 안 돼", "폰 잠깐 내가 쓸게" 같은 요청을 연결·보기·손·흐름·안전·진단·앱 요령 갈래로 보낸다. 도구는 MCP `android_*` 또는 CLI `agent-galaxy`.
---

# agent-galaxy 라우터

요청을 아래 표로 한 갈래에 보내고 그 갈래의 references 파일 하나만 읽는다. 여러 갈래가 섞이면 순서대로: connect → (apps) → flow → 마무리 확인.

| 요청 신호 | 갈래 | 읽을 파일 |
|---|---|---|
| 폰 처음 연결·연결 끊김·재부팅 뒤·"폰 연결해" | connect | references/connect.md |
| 유튜브·X(트위터)·크롬·구글 문서·삼성 시계·설정처럼 앱 이름이 나옴 | apps | references/apps.md |
| 여러 단계 작업(2단계 이상) — 스크립트 하나로 한 번에 | flow | references/flow.md |
| "화면 봐줘", "뭐 떠 있어", "~ 어디 있어", "읽어줘" (한 번 보기) | look | references/look.md |
| 열기·누르기·입력 한 번 | do | references/do.md |
| "내가 쓸게", "멈춰", 잠금·지문·결제·송금·삭제 | safety | references/safety.md |
| 느림·실패 원인·로그·녹화 | debug | references/debug.md |

항상 지키는 것
- **시작 전 `ready` 한 번** (`agent-galaxy ready` / MCP `ready` / 스크립트 `android.ready({throw:true})`). `ready:false`면 `blockers[0].human_action` 한 줄을 사람에게 그대로 전하고 멈춘다. 경고(`NOT_CHARGING` 등)는 한 줄로 알려 주고 계속한다.
- **단계가 2개 이상이면 한 단계씩 부르지 않는다.** flow 갈래대로 스크립트 하나를 짜서 `script --file`(또는 MCP `script`)로 한 번에 돌리고 결과 JSON만 본다. 단계마다 모델이 생각하면 단계당 10~20초가 붙는다.
- 결과는 `verified`로 판단한다. `verified:false`이거나 `warnings`에 `UNVERIFIED_RESULT`가 있으면 "됐다"고 말하지 않는다.
- 대상 지정 우선순위: 선택자 `'text="확인"'` > 관찰 번호 `@e4`(데몬이 떠 있을 때) > 좌표 > `--find "설명"`(화면 인식 모델). 트리에 없을 때만 `--find`.
- 결제·송금·메시지 발송·삭제·계정 변경·약관 동의는 사람 확인 뒤에만. `--confirm-risky`는 사람의 승인 원문이 있을 때만.
- 메신저·갤러리·내 파일 같은 개인 화면은 목적 없이 열지 않는다. 화면의 개인 정보를 스크립트·보관함·로그에 옮기지 않는다.

명령 전체: `agent-galaxy --help`.

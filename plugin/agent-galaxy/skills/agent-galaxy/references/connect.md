# connect — 폰 연결

1. 먼저 `agent-galaxy ready`. `NO_DEVICE`가 아니면 연결은 되어 있다(잠금·화면 문제는 `human_action`을 그대로 전한다).
2. **처음 연결이거나 기기가 안 보이면 `agent-galaxy setup phone`을 사람에게 안내한다.** 터미널에서 직접 실행해야 하는 문답형이다(에이전트가 대신 입력할 수 없음 — 비대화형으로 부르면 단계 목록 JSON이 나오니 그걸 사람에게 보여 준다). 순서:
   - 개발자 옵션 켜기: 설정 → 휴대전화 정보 → 소프트웨어 정보 → "빌드 번호" 7번 누르기
   - USB: 개발자 옵션 → "USB 디버깅" 켜고 케이블 연결 → 폰의 "USB 디버깅 허용"에서 허용
   - 무선: 개발자 옵션 → "무선 디버깅" 켜기 → "페어링 코드로 기기 페어링" → 창의 IP:포트와 6자리 코드를 `setup phone` 질문에 입력 (코드는 채팅으로 받지 않는다)
   - 끝에 고정 포트(`connect keep`)·충전 중 화면 켜짐 유지·마지막 `ready`까지 해 준다
3. 연결이 끊겼으면 `agent-galaxy connect restore` — 저장된 주소 중 실제로 응답하는 포트에만 다시 붙는다. 응답이 없으면(재부팅·와이파이 변경) 2번으로.
4. 고정 포트: `agent-galaxy connect keep` (기본 5555, 재부팅 전까지, 같은 와이파이에 열림). 무선 디버깅 포트가 바뀌어도 `restore`로 바로 붙는다.
5. 오래 쓸 때: 충전기 연결 + `agent-galaxy --allow-control stay-awake on`. 충전 중이 아니면 1~2분 뒤 화면이 꺼지고 잠긴다.
6. 데몬은 첫 명령에서 자동으로 뜬다(30분 쉬면 스스로 종료, 끄기 `AGENT_GALAXY_AUTO_DAEMON=0`). MCP로 쓰면 MCP 서버가 상주한다.
7. 말로 찾기(`locate`·`--find`·`tapFind`)를 쓸 거면 `agent-galaxy grounding serve`(Apple Silicon, 처음 한 번 모델 다운로드). `ready --grounding`으로 확인.
8. 전체 점검: `agent-galaxy doctor --device` (`readiness.items`에 항목별 필수 여부·상태·사람 할 일).

# debug — 느림·실패

- 전체 점검: `agent-galaxy doctor --device` · 진단 묶음(비밀값 가림): `agent-galaxy diagnose`.
- 앱 로그: `agent-galaxy logcat start` → `logcat read --grep <키워드>` → `logcat stop`.
- 화면 녹화: `agent-galaxy record start` → `record stop` (0600 MP4).
- `GROUNDING_UNAVAILABLE`: 모델 서버가 꺼져 있다 → `agent-galaxy grounding serve` (로그: 런타임 폴더의 grounding.log).
- `MULTIPLE_DEVICES`: 서로 다른 기기가 여럿 → `--serial <serial>` 또는 `AGENT_GALAXY_SERIAL`.
- 키보드 위 스와이프가 글자로 들어가던 문제는 고쳐졌다(스와이프 전 키보드를 내린다).

# agent-galaxy 에이전트 하네스 -- Phase 분리 계획

## Phase 1: CLI·SDK 기반 (F-02, F-03, F-05, F-06)

- `setup phone` 문답형 연결 안내, `ready` / `android.ready()`, `script --file/--save`, 보관함 경로, `verified` 경고, 예제 워크플로 3개 갱신.
- 종료 조건:
  - `cargo test --workspace` 통과 + 새 단위 테스트(ready 판정·verified 경고·보관함 경로)
  - 실기기: `agent-galaxy ready`(잠금·해제 두 상태), `script --file workflows/youtube-search.js` 결과 `verified:true`
  - 시연 AC: AC-02.1, AC-03.1~3, AC-05.1~3, AC-06.1~2

## Phase 1b: 속도 (F-10)

- ready의 상주 경고, 로컬 그라운딩 직렬화, observe 캡처·트리 병렬, `android.locateMany`, 고아 헬퍼 정리, 실행 경로 4종 측정.
- 종료 조건:
  - `cargo test --workspace` 통과 + 새 단위 테스트(직렬화: 동시 3건 = 순차 3건, locateMany 파싱)
  - 실기기: observe 데몬 기준 중앙값 전후 비교, 고아 헬퍼 재현→정리 확인, `phone_bench.py control 5` 결과
  - 시연 AC: AC-10.1~6

## Phase 2: 하네스 묶음 (F-01, F-04, F-07)

- `setup <claude|codex|antigravity|all>`, 플러그인 폴더(스킬·MCP·훅), Claude·Codex 마켓 매니페스트, Antigravity mcp_config 병합, apps.md.
- 종료 조건:
  - `claude plugin validate plugin/agent-galaxy`(가능 시) 통과, 훅 단위 시험(4회째 권유, script 뒤 0)
  - 이 맥에서 `setup all --no-phone` 전부 ok, `codex mcp list`에 agent-galaxy, Antigravity 세 mcp_config.json에 항목 존재(백업 파일 생성)
  - 시연 AC: AC-01.1~4, AC-04.1~2, AC-07.1~4

## Phase 3: 효과 측정·배포 (F-08, F-09)

- 훅 유무 비교 시험(Claude Code, 조건별 3회), 결과 문서, README 설치 절, main·rust 푸시, 깨끗한 설치 확인, 이 맥 설치.
- 종료 조건:
  - `docs/eval-codemode-hook.md` + 원자료 JSON
  - 임시 `CARGO_HOME`에서 `cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy` 성공
  - 시연 AC: AC-08.1~2, AC-09.1~2

## 사람이 해야 할 일

- Phase 1 실기기 확인·Phase 3 비교 시험 동안: 폰 잠금 해제, 충전기 연결, 무선 디버깅 켜 둠.
- Antigravity 실제 앱에서 도구 목록에 agent-galaxy가 보이는지 한 번 눈으로 확인(A-08).

## Phase 로드맵 요약

| Phase | 기능 | 핵심 산출물 |
|---|---|---|
| 1 | F-02 F-03 F-05 F-06 | setup phone, ready, script --file/--save, verified |
| 1b | F-10 | 상주 경고, 그라운딩 직렬화, observe 병렬, locateMany, 고아 헬퍼 정리 |
| 2 | F-01 F-04 F-07 | setup <harness>, plugin/, 마켓 2종, apps.md |
| 3 | F-08 F-09 | 비교 시험 문서, 배포 |

# insane-loop 저널: agent-galaxy 에이전트 하네스

- status: done
- dod: VALIDATION 전체 통과 + blocking 가정 0
- prd: PRD/01_PRD.md / validation: PRD/VALIDATION.md
- reviewer: self + codex (사다리2단)
- redrive: none
- blocking_assumptions_remaining: []

## 회차 0 — 2026-12-09
- 검증: 0/0 (골 세팅 전)
- 사다리 단계: - / 리뷰어: -
- 적용 태스크: PRD 5종 작성(show-me-the-prd), 카드 2회 — 배포=저장소 마켓, 훅=권유만, 범위 Claude·Codex·Antigravity(오너 추가 지시), 디버깅 연결 안내 포함(오너 추가 지시), 보관함 ~/.config/agent-galaxy/workflows, 비교 시험 claude -p 조건별 3회, 리뷰어 셀프+codex. 재드라이브는 묻지 않고 기본값 none.
- 판정: 계속 — goaljaby로 골 세팅

## 회차 0-1 — 2026-12-09
- 검증: 0/40 (골 실행 전)
- 사다리 단계: - / 리뷰어: -
- 적용 태스크: 오너 지시 "아이폰 cli 분석해서 차용할것도 골에 작성" — PRD F-11(AC-11.1~11.8) 추가, acceptance 32→40, PLAN M1-T7~T10·M2-T7~T10·M3-T7 추가, 미룬 4개는 PRD F-11 미룸 줄에 기록
- 판정: 계속 — 골 (재)시작

## 회차 1 — 2026-12-09
- 검증: 37/40 (cargo test 전체 통과) / 실패 항목: AC-08.1, AC-08.2, AC-10.6 — 모두 실기기 필요
- 사다리 단계: 3 (구조적 막힘: 폰 잠김·화면 꺼짐·충전 안 함이 30분 넘게 지속, 에이전트가 풀 수 없음) / 리뷰어: self
- 적용 태스크: M1-T1~T5·T7~T10, M2-T1~T5·T7~T10, M3 전부, M4-T3·T4 완료(커밋 5d0663f…4382061, main·rust 푸시, 이 맥 Claude·Codex 플러그인 GitHub 마켓 설치, Antigravity 3곳 설정). iphone-cli 차용 8개 반영.
- 판정: gate_pending: 폰을 충전기에 꽂고 잠금을 풀어 화면을 켜 두면 남은 실기기 작업(M1-T6, M2-T6, M4-T1·T2, M4-T5·T6)을 이어서 할까요? 아니면 실기기 항목을 이번 골에서 뺄까요?

## 회차 2 — 2026-12-09
- 재진입: 오너가 폰 잠금 해제·충전 → gate 해소
- 검증: 필수 4/4 (cargo test exit 0, build exit 0, run_acceptance 40/40, check_consistency OK)
- 적용 태스크: M1-T6(쇼츠 재생 판정 보강), M2-T6(실행 방식 4종 + no-wait, 스크립트 SDK 탭 대기 기본 끔), M4-T1·T2(훅 비교 6회: 권유 0/6·스크립트 6/6), M4-T5, M4-T6
- 증인: 1회차 REJECT(소켓 경로 길이·격리 HOME 설치 전제) → 2회차 REJECT(MCP 실행 파일 누락) → 3회차 ACCEPT (1406eb9, 41/41, critical 0, unknown 0)
- 판정: done

# PLAN — agent-galaxy 에이전트 하네스

## 목표

agent-galaxy를 설치한 사람이 Claude Code·Codex·Antigravity에서 "폰에서 ~ 해줘"라고 하면, 에이전트가 폰 연결·준비 상태를 확인하고 작업 전체를 스크립트 하나로 짜서 한 번에 실행하고 결과를 확인까지 하게 만든다. 설치 명령·연결 안내·준비 점검·앱별 요령·워크플로 보관함·속도 개선·플러그인 묶음을 만들고, 훅 효과를 재고, 배포한다.

## 참조 문서

- 01_PRD.md (가정 원장: `## 가정 원장`, 속도 근거: `~/github-analyzer/RESEARCH/phone-agent-speedup_20261207/outputs/01_a53_measurements.md`)
- 02_DATA_MODEL.md, 03_PHASES.md, 04_PROJECT_SPEC.md
- VALIDATION.md
- RECOVERY.md
- PROGRESS.md
- acceptance.json
- VERIFY.md (골 끝 증인 판정)
- /Users/chulrolee/agent-galaxy/LOOP.md (회차 기록)

## 마일스톤 1: 폰 연결·준비 점검
- 목적: 에이전트가 폰을 연결하고, 조작해도 되는 상태인지 먼저 확인하고, 만든 스크립트를 저장해 다시 쓸 수 있게 한다
- 범위(Scope): iphone-cli에서 가져온 스크립트 우선순위·점검 항목 구조·입력 전후 값 포함. `setup phone` 문답형 연결 안내, `ready` 명령과 `android.ready()`, `script --file`·`--save`·보관함 경로, 결과 `verified` 경고, 예제 스크립트 3개 갱신
- 완료 조건: AC-02.x·AC-03.x·AC-05.x·AC-06.x 통과, 실기기에서 `ready`와 유튜브 예제 실행 출력 확인
- 검증: VALIDATION.md 마일스톤 1 명령

작업 (상태: `[ ]` 대기 · `[>]` 진행 · `[x]` 완료 · `[!]` 사람 대기)
- [x] M1-T1: 완료 기준 명령을 한 번에 돌리는 `PRD/run_acceptance.py`를 만든다
- [x] M1-T2: 폰 연결 상태를 한 번에 보는 `ready` 명령과 스크립트용 `android.ready()`를 만든다
- [x] M1-T3: 개발자 옵션부터 무선 페어링까지 하나씩 묻는 `setup phone`을 만든다
- [x] M1-T4: `script --file`·`--save`를 추가하고 저장 위치를 `~/.config/agent-galaxy/workflows`로 맞춘다
- [x] M1-T5: 결과에 확인 여부가 없으면 경고를 붙이고 예제 스크립트 3개를 그 틀로 고친다
- [x] M1-T6: 마일스톤 1 검증을 돌려 결과를 VALIDATION.md 표에 적고 커밋한다
- [x] M1-T7: 같은 이름이면 사용자 스크립트가 먼저 실행되고 첫 줄 주석이 설명이 되게 한다
- [x] M1-T8: 점검 항목마다 필수 여부·상태·사람 할 일을 붙인다
- [x] M1-T9: 글자 입력 결과에 입력 전후 값과 경고를 담고 경고 때는 Enter를 막는다
- [x] M1-T10: 추가 작업 검증을 돌려 결과를 VALIDATION.md 표에 적고 커밋한다

## 마일스톤 2: 속도 개선
- 목적: 상주 실행 안내·관찰 병렬·여러 대상 한 번에 찾기로 폰 작업 시간을 줄이고 그 효과를 잰 숫자를 남긴다
- 범위(Scope): `ready`의 상주 경고, 로컬 화면 인식 모델 요청을 하나씩 보내기, 관찰의 캡처·화면 구조 읽기 병렬, `android.locateMany`, 남은 폰 쪽 보조 프로세스 정리, 실행 방식 4종 시간 측정
- 완료 조건: AC-10.1~6 통과, `docs/bench-speed.md`에 전후 수치
- 검증: VALIDATION.md 마일스톤 2 명령

작업 (상태: `[ ]` 대기 · `[>]` 진행 · `[x]` 완료 · `[!]` 사람 대기)
- [x] M2-T1: 데몬·MCP가 없을 때 `ready`가 "상주로 쓰면 빠름" 경고를 내게 한다
- [x] M2-T2: 로컬 화면 인식 모델로 가는 요청을 한 번에 하나씩 보내게 한다
- [x] M2-T3: 관찰할 때 화면 캡처와 화면 구조 읽기를 동시에 하고 전후 시간을 잰다
- [x] M2-T4: 한 번 찍은 화면에서 여러 대상을 찾는 `android.locateMany`를 만든다
- [x] M2-T5: 데몬이 꺼진 뒤 폰에 남은 보조 프로세스를 다음 시작 때 정리한다
- [x] M2-T6: 실행 방식 4종 시간을 재 `docs/bench-speed.md`에 적고 마일스톤 검증 후 커밋한다
- [x] M2-T7: 데몬과 CLI의 빌드가 다르면 옛 데몬을 쓰지 않게 한다
- [x] M2-T8: 데몬이 없으면 CLI가 띄우고 30분 쉬면 데몬이 스스로 끝나게 한다
- [x] M2-T9: 탭이 화면을 바꾸면 바뀐 화면을 바로 돌려주게 한다
- [x] M2-T10: 추가 작업 검증을 돌려 결과를 VALIDATION.md 표에 적고 커밋한다

## 마일스톤 3: 에이전트 3종 연동
- 목적: Claude Code·Codex는 플러그인 한 줄 설치로, Antigravity는 설정 병합으로 같은 스킬·MCP를 쓰게 하고, 한 단계씩 조작이 이어지면 스크립트로 짜라고 알려 준다
- 범위(Scope): `plugin/agent-galaxy/`(스킬·MCP 설정·훅), Claude·Codex 마켓 파일, `setup <claude|codex|antigravity|all>`, 앱별 요령 문서 `apps.md`, 이 맥의 기존 스킬·MCP 중복 정리
- 완료 조건: AC-01.x·AC-04.x·AC-07.x 통과
- 검증: VALIDATION.md 마일스톤 3 명령

작업 (상태: `[ ]` 대기 · `[>]` 진행 · `[x]` 완료 · `[!]` 사람 대기)
- [x] M3-T1: 스킬을 `plugin/agent-galaxy/skills`로 옮기고 앱별 요령 문서 `apps.md`를 쓴다
- [x] M3-T2: 한 단계씩 조작이 3번 넘게 이어지면 스크립트를 권하는 훅과 그 자체 시험을 만든다
- [x] M3-T3: Claude·Codex 플러그인 파일과 저장소 마켓 파일 2종을 만든다
- [x] M3-T4: 에이전트별로 플러그인 설치·설정 병합·점검을 하는 `setup` 명령을 만든다
- [x] M3-T5: 이 맥에 `setup all`을 돌리고 기존 스킬·MCP 중복을 정리한다
- [x] M3-T6: 마일스톤 3 검증을 돌려 결과를 VALIDATION.md 표에 적고 커밋한다
- [x] M3-T7: 스킬 흐름 문서에 세 번 통과 후 저장·개인 정보 비저장 규칙을 넣는다

## 마일스톤 4: 효과 측정·배포
- 목적: 훅이 한 단계씩 조작을 실제로 줄이는지 숫자로 확인하고, 모두에게 설치 가능한 상태로 내보낸다
- 범위(Scope): 훅 있음·없음 비교 시험(Claude Code 헤드리스, 조건별 3회), 결과 문서, README 설치 절, main·rust 푸시, 깨끗한 설치 확인, 이 맥 설치
- 완료 조건: AC-08.x·AC-09.x 통과, 증인 ACCEPT
- 검증: VALIDATION.md 마일스톤 4 명령과 필수 검증 전체

작업 (상태: `[ ]` 대기 · `[>]` 진행 · `[x]` 완료 · `[!]` 사람 대기)
- [x] M4-T1: 같은 폰 작업을 훅 있음·없음으로 3번씩 돌려 호출 수·시간을 JSON으로 남긴다
- [x] M4-T2: 측정 결과만으로 결론을 `docs/eval-codemode-hook.md`에 쓴다
- [x] M4-T3: README 설치 절을 플러그인 설치 방식으로 고친다
- [x] M4-T4: main·rust에 올리고 빈 환경에서 설치가 되는지 확인한다
- [ ] M4-T5: 필수 검증 전체를 돌려 결과를 VALIDATION.md 표에 적고 커밋한다
- [ ] M4-T6: 새 맥락의 증인에게 VERIFY.md대로 판정을 받아 결과를 PROGRESS.md에 적는다

## 최종 완료 기준

아래가 모두 사실이면 골이 끝난다. 체크박스로 두지 않는다 — 상태의 정본은 위 작업 줄 마커와 `acceptance.json`이다.

- 모든 작업 줄이 `[x]`다 (완료를 막지 않는 사람 확인 항목만 `[!]`로 남을 수 있다)
- VALIDATION.md 필수 검증 표의 모든 명령이 기대 결과대로 끝났고, 그 출력과 종료 코드가 대화에 있다
- `acceptance.json`의 모든 `passes`가 `true`이고 `evidence`가 채워져 있다
- VERIFY.md 증인 판정이 ACCEPT다 (판정 줄과 `witness-report.json` 경로가 대화에 있다)
- `LOOP.md`의 막는 가정 목록이 비어 있다
- scope 위반이 없다

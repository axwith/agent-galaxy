# PROGRESS

## 재개 순서

골을 처음 시작할 때, 대화가 요약된 뒤, 기억이 확실하지 않을 때 이 순서를 그대로 따른다.

1. 이 파일(PROGRESS.md)을 끝까지 읽는다. `BLOCKED:` 줄이 아직 풀리지 않았으면 그 사유부터 본다.
2. PLAN.md에서 `[>]` 줄을 찾는다. 없으면 첫 `[ ]` 줄이 다음 작업이다.
3. `git log --oneline -5`로 마지막 체크포인트 커밋을 확인하고 아래 `체크포인트 커밋`과 맞는지 본다.
4. VALIDATION.md 필수 검증 명령을 한 번씩 돌려 지금 상태를 확인하고, 출력과 종료 코드를 대화에 보인다.
5. 그 작업부터 이어서 한다.

## 골 검토 요약 (Step 8 자동 생성)

- 목표: 설치한 사람의 에이전트(Claude Code·Codex·Antigravity)가 폰 연결·준비 확인 → 스크립트 한 번 실행 → 결과 확인까지 하게 만든다
- 마일스톤: 폰 연결·준비 점검 / 속도 개선 / 에이전트 3종 연동 / 효과 측정·배포 (iphone-cli 차용 F-11 포함)
- 필수 검증: cargo test --workspace --release · cargo build --release · python3 PRD/run_acceptance.py(40/40) · check_consistency.py PRD
- scope 잠금: Antigravity 훅·단계별 조작 차단·git 히스토리 정리·폰 앱 설치 안 함, 설정 파일 백업 없이 덮어쓰기 금지, 비공개 출처·내부 경로 공개 금지

---

## 현재 골

agent-galaxy를 설치한 사람이 Claude Code·Codex·Antigravity에서 폰 작업을 연결 확인 → 스크립트 한 번 실행 → 결과 확인까지 하게 만든다.

## 현재 마일스톤

완료 — 모든 마일스톤 [x], 증인 ACCEPT (2026-12-09)

## 체크포인트 커밋

작업이 검증을 통과해 커밋할 때마다 한 줄씩 더한다. 작업이 끝났는지는 PLAN.md 마커가 정본이고, 이 표는 되돌릴 기준점을 찾는 기록이다.

| 작업 ID | 커밋 | 통과한 검증 |
| --- | --- | --- |
| (계획) | 9043edd | 골 문서 커밋 |
| M1-T1 | 5d0663f | run_acceptance.py --only 필터 동작 |
| M1-T2 | 19b45ab | cargo test ready_*·sdk_ready, run_acceptance AC-03·AC-10.1·AC-11.5 5/5, 실기기 ready(LOCKED·SCREEN_OFF·NOT_CHARGING) |
| M1-T3 | 9e9da7c | setup_phone_* 3개, 가짜 터미널 대화형 실행(고정 포트 감지·stay-awake·LOCKED 안내) |
| M1-T4·T7 | ea8f410 | script_* 5개, CLI --save/--list/--name/--file 스모크 |
| M1-T5 | f61e1ee | unverified_result_warning, AC-06 2/2 |
| M1-T8 | 8c7a41d | doctor --device readiness 항목 실기기 출력 |
| M1-T9 | 09d00c2 | type_reports_value_change (실기기 입력은 잠금으로 미실시) |
| M2-T2 | 1fa2761 | grounding_local_serialized (가짜 서버 최대 동시 1) |
| M2-T3 | 7238bb9 | observe_capture_tree_parallel, A53 데몬 observe 1.389→0.747초 |
| M2-T4 | acebbcb | sdk_locate_many, 실기기 잠금 화면 2건 요소 일치 |
| M2-T5 | e4d75a3 | stale_helper_cleanup, 실기기 고아 helper 정리 |
| M2-T7·T8 | 3b6e0f1 | daemon_build_stamp_mismatch·daemon_autostart_and_idle_exit, 실기기 자동 기동·이전 빌드 교체 |
| M2-T9·T10 | 292501a | tap_returns_changed_screen·tap_no_wait_skips_screen, AC-10·11.3·11.4·11.7 8/9(AC-10.6 폰 대기) |
| M3-T1·T7 | cbbefa4 | AC-02.4·04·11.8 4/4 |
| M3-T2 | e24ad8d | codemode_nudge --selftest |
| M3-T3 | e864824 | claude plugin validate 플러그인·마켓 둘 다 통과 |
| M3-T4 | 6a90e72·df2578d | harness_tests 3개, AC-01.2(설치 후)·01.3 |
| M3-T5 | 20751e4 | 이 맥 setup all 적용, AC-01.1·01.4·07.3·07.4·09.2 5/5 |
| M3-T6 | (이 커밋) | cargo test 전체 통과, AC-01·04·07·11.8 11/11 |
| M4-T6 | (이 커밋) | 증인 3회차 ACCEPT — `python3 PRD/verify_witness.py … --work HEAD` exit 0, 1406eb9, checks 41/41·critical 0·unknown 0 (minor 26: seed에서도 통과하는 검사 — 대부분 새 시험 이름이 seed에 없어 cargo test 필터가 0건으로 통과) |
| M4-T5 | 1cc8922 | 15:05~15:06 필수 검증 4/4: cargo test exit 0(FAILED 0), build exit 0, run_acceptance 40/40 exit 0, check_consistency OK exit 0 |
| M4-T1·T2 | 33785b5 | eval 6회(훅 있음·없음 3회씩) 전부 완료, 권유 0/6·스크립트 사용 6/6, 벽시계 중앙값 312.0초 대 148.5초(훅 미발동이라 훅 탓 근거 없음). summary.json이 AC-08.1 glob에 섞여 KeyError → 요약을 폴더 밖(docs/eval-codemode-hook-summary.json)으로. AC-08 2/2 |
| M2-T6 | b2d2fdb | phone_bench control 5 → docs/bench-speed/control.json, AC-10·11.3·11.4·11.7 9/9, 스크립트 탭 대기 끔 후 youtube-search 9.81초(이전 12.67초) |
| M1-T6 | 306f34e | 14:36 잠금 해제 후 마일스톤 1 검증: cargo test 전체 ok, AC 16/16, ready:true(충전 중), youtube-search verified:true 12.67초. 쇼츠는 액티비티가 안 바뀌고 버튼 라벨이 트리에 없어 첫 실행이 verified:false(거짓 실패) → 재생 위치 라벨("N초 중 N")을 증거로 추가 |

## 마지막 검증 결과

```text
2026-12-09 14:10 KST (4382061)
cargo test --workspace --release  → 전체 통과 (core 43 · mcp 17 · protocol 4 · 기타 2)
python3 PRD/run_acceptance.py     → 37/40 passed, exit 1
  FAIL AC-08.1  docs/eval-codemode-hook/*.json 없음 (훅 비교 시험 미실행 — 폰 잠김)
  FAIL AC-08.2  docs/eval-codemode-hook.md 없음 (같은 이유)
  FAIL AC-10.6  docs/bench-speed/control.json 없음 (실행 방식 4종 측정 미실행 — 폰 잠김)
agent-galaxy ready                → ready:false, LOCKED·SCREEN_OFF, NOT_CHARGING
```

## 실패 시도

| 시도 | 변경 | 결과 | 배운 점 |
| --- | --- | --- | --- |
| youtube-search 실기기 1회차 | 없음 | verified:false, 실제 화면은 쇼츠 재생 중 | 쇼츠는 같은 HomeActivity 안에서 열리고 구독·공유 라벨이 트리에 안 나옴 → 재생 위치 라벨로 판정 |
| 증인 2회차 (8c56265) | 소켓 시험·준비 단계 수정 | REJECT: critical 1 — AC-01.2만 남음(AC-11.4·CI 통과) | 준비에서 agent-galaxy만 복사해 setup이 "agent-galaxy-mcp not found → 설치" 안내를 냄(격리 HOME 재현). cargo install은 두 실행 파일을 함께 설치하므로 준비도 둘 다 복사 → 같은 조건에서 `cargo/bin` 안내 확인 |
| 증인 1회차 (1cc8922) | 없음 | REJECT: critical 3 — AC-01.2(격리 HOME에 ~/.cargo/bin/agent-galaxy 없음), AC-11.4·CI rust-tests(daemon_autostart_and_idle_exit, ipc.rs:395 elapsed<300ms) | 증인 TMPDIR(…/goaljaby-witness-*/home/tmp)에서 소켓 경로 104바이트 → macOS 한도 초과로 bind 즉시 실패. 길이 84 TMPDIR로 재현·d.sock(101바이트)은 통과. 가설 기각: 유휴 환경변수 덮어쓰기·스레드별 설정 미적용(경로만 줄이면 같은 코드로 통과). 수정: 소켓 시험은 /tmp 아래 짧은 임시 폴더 + 서버 Ok 확인. 실제 데몬 소켓은 약 60바이트라 해당 없음. AC-01.2는 VERIFY 준비에 빌드 결과를 격리 HOME의 ~/.cargo/bin에 복사(기준의 전제 재현, seed는 setup 없어 여전히 실패) |
| phone_bench control 2회차 | ANDROID_SERIAL 지정 | `wait --text 디스플레이` 10초 초과 | 설정 첫 화면에 공유 카드가 생겨 "디스플레이"가 아래로 밀림 → 시작 때 scroll --until |
| phone_bench control 3회차 | 위 둘 | 통과. 단 선택자 탭 5.0초 | 0.4.0 탭 뒤 화면 대기가 탭마다 약 2.6초 → `--no-wait` 경로 추가로 분리 측정, 스크립트 SDK는 대기 기본 끔(script_tap_skips_change_wait) |
| phone_bench control 1회차 | 없음 | `adb: more than one device` | 같은 폰이 고정 포트와 mDNS 두 경로로 잡힘 → ANDROID_SERIAL 지정 |

## 결정 기록

모호한 점이 생기면 되돌리기 쉬운 기본값을 골라 여기에 적고 계속한다. 되돌리기 어려운 결정만 RECOVERY.md의 BLOCKED 종료로 넘긴다.

| 날짜 | 결정 | 이유 | 되돌리기 쉬움? |
| --- | --- | --- | --- |
| 2026-12-09 | 다른 세션이 PRD에 넣은 F-10(속도)을 마일스톤 2로 포함 | 03_PHASES.md Phase 1b와 맞춤 | 예 |
| 2026-12-09 | iphone-cli(MIT) 차용: `setup phone`은 "점검 → 사람 할 일 안내 → Enter → 재점검" 반복(iph `src/setup.rs:25-53`), `ready` 항목마다 `required`·`status`·`user_action`(iph `src/doctor.rs:44-58`) | 비교 문서 `~/github-analyzer/30-analysis/_compare/iphone-cli_vs_agent-galaxy.md` | 예 |
| 2026-12-09 | 오너 지시로 iphone-cli 차용 8개를 PRD F-11·acceptance(40개)·PLAN 추가 작업으로 넣음. 미룸 4개(설치 스크립트·클립보드 확인·잠금 두 신호·복원 기록)는 F-11 미룸 줄 | 오너 "차용할것도 골에 작성해야지" | 예 |
| 2026-12-09 | M1-T4에서 같은 이름이면 사용자 보관함 스크립트가 내장보다 먼저 실행되게 한다 | 현재 `scripting.rs` `list_scripts`가 내장을 먼저 넣고 `find_script`가 첫 일치를 써서 내장이 이김(코드 판독, 실행 재현 전) | 예 |

## 현재 가장 안정적인 상태

골 실행 전 — 초기 상태 (main 3738e87)

## 다음 단계

PLAN.md의 마일스톤 1부터 시작

## 리스크 / 블로커

- M1-T6(마일스톤 1 실기기 검증: 잠금 해제 상태 ready, youtube-search verified:true)은 폰 잠금 해제 대기 — 2026-12-09 13:40 ready: LOCKED·SCREEN_OFF. AC-02.4는 플러그인 폴더(M3) 뒤에 통과 예정.
- 실기기 항목(AC-03 실측, AC-10.3·10.6, AC-08)은 폰 잠금 해제·충전이 필요하다. 이 맥의 A53은 충전기를 빼면 1~2분 내 잠긴다.
- 같은 저장소에서 다른 세션이 `workflows/x_to_docs.py`·`x-search-latest.js`를 고치는 중(미커밋). 경로 지정 커밋만 한다.
- 막는 가정 없음. 미확인 가정 A-01(claude plugin CLI 자동 설치), A-08(Antigravity 훅 없음)은 실측으로 확인.

해소(2026-12-09 14:36): 오너가 폰 잠금 해제·충전 → 아래 BLOCKED는 끝난 기록이다. 남은 작업 모두 완료, 증인 3회차 ACCEPT.

```text
(해소됨) BLOCKED: 남은 작업은 모두 잠금 해제된 폰이 필요하다 (2026-12-09 13:40~14:10 계속 LOCKED·SCREEN_OFF, 충전기 분리)
- 실패한 명령 또는 기준: AC-08.1, AC-08.2 (훅 비교 시험), AC-10.6 (실행 방식 4종 측정), M1-T6 실기기 검증(잠금 해제 ready, youtube-search verified:true)
- 시도 1: 13:40 agent-galaxy ready → LOCKED·SCREEN_OFF → 폰 없이 되는 작업(M2·M3·M4-T3·T4)을 먼저 진행
- 시도 2: 14:05 ready → LOCKED·SCREEN_OFF, scripts/eval_codemode_hook.py 실행 → PHONE_NOT_READY로 즉시 멈춤
- 시도 3: 14:10 ready → LOCKED·SCREEN_OFF (에이전트는 PIN·지문을 대신 넣지 않는다)
- 재개 확인: /goal 재설정 직후 시스템 시각 14:08 ready → 여전히 LOCKED·SCREEN_OFF·NOT_CHARGING(배터리 82%, wifi 172.30.1.95:5555 연결은 정상). 같은 사유로 계속 멈춤
- 다음 안전한 선택지:
  1) 폰을 충전기에 꽂고 잠금을 푼 뒤 화면을 켠 채로 두고 /insane-loop로 재개 → M1-T6 → M2-T6(phone_bench control) → M4-T1(python3 scripts/eval_codemode_hook.py --n 3, 약 20~30분) → M4-T2 → M4-T5 → M4-T6
  2) 실기기 항목을 이번 골에서 빼기로 사람이 정하면 PRD 완료 기준(AC-08·AC-10.6)을 고쳐야 한다(사람 결정)
```

막혀서 멈출 때는 이 섹션에 `BLOCKED:` 블록을 적는다(형식은 RECOVERY.md).

## 인수인계 메모

이 PROGRESS.md는 골잡이가 생성한 실행 로그다. 작업 상태의 정본은 PLAN.md 체크리스트(`[ ]`/`[>]`/`[x]`/`[!]`), 완료 기준의 정본은 `acceptance.json`이다. 이 파일에는 커밋 해시·검증 요약·결정·리스크·인수인계를 체크포인트마다 남긴다.

## 골 시작 기록
- 시작 시각: 2026-12-09T04:12:08Z
- 시작 커밋: 3738e87
- 사용 CLI: claude_code
- 컴팩트 후 본문 길이: 618자

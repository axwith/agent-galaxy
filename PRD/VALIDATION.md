# VALIDATION — agent-galaxy 에이전트 하네스

모든 명령은 저장소 루트(`/Users/chulrolee/agent-galaxy`)에서 실행한다.

## 필수 검증

골을 끝내기 전에 아래 명령을 모두 실행한다. 실행할 때마다 명령의 실제 출력과 종료 코드(exit code)를 대화에 그대로 보이고, 이 표의 오른쪽 두 칸을 실제 결과로 채운다. 표에 적힌 명령과 기대 결과는 고치지 않는다.

| 명령 | 기대 결과 | 마지막 실행 결과 | 실행 시각 |
| --- | --- | --- | --- |
| `cargo test --workspace --release` | exit 0, 출력에 `FAILED` 없음 | exit 0, core 44·mcp 17·protocol 4·기타 2 통과, `FAILED` 0건 (HEAD 33785b5) | 2026-12-09 15:05 |
| `cargo build --release` | exit 0 | exit 0, `Finished release` | 2026-12-09 15:05 |
| `python3 PRD/run_acceptance.py` | exit 0, 출력 마지막 줄 `40/40 passed` | exit 0, `40/40 passed` (AC-09.1 클린 설치 41.9초 포함) | 2026-12-09 15:06 |
| `python3 /Users/chulrolee/.claude/plugins/cache/gptaku-plugins/goaljaby/0.11.0/skills/goaljaby/scripts/check_consistency.py PRD` | exit 0 | exit 0, `OK: PRD(01_PRD.md) 40 · VALIDATION 40 · acceptance 40` | 2026-12-09 15:06 |

`PRD/run_acceptance.py`는 마일스톤 1의 첫 작업으로 만든다: acceptance.json의 `check_command`를 저장소 루트에서 차례로 실행해 항목별 통과·실패와 `N/40 passed`를 출력하고, 하나라도 실패하면 exit 1. acceptance.json은 읽기만 한다.

## 마일스톤별 검증

각 마일스톤 끝에 실행하고, 출력과 종료 코드를 대화에 보인다.

```bash
# 마일스톤 1 (폰 연결 안내·준비 점검·보관함)
cargo test --workspace --release && python3 PRD/run_acceptance.py --only AC-02,AC-03,AC-05,AC-06,AC-11.1,AC-11.2,AC-11.5,AC-11.6
./target/release/agent-galaxy ready            # 실기기: 잠금·해제 두 상태의 출력을 보인다
./target/release/agent-galaxy --allow-control script --file workflows/youtube-search.js --args '{"query":"Claude Code"}'
# 마일스톤 2 (속도)
python3 PRD/run_acceptance.py --only AC-10,AC-11.3,AC-11.4,AC-11.7
# 마일스톤 3 (에이전트 3종 연동)
python3 PRD/run_acceptance.py --only AC-01,AC-04,AC-07,AC-11.8
# 마일스톤 4 (효과 측정·배포)
python3 PRD/run_acceptance.py --only AC-08,AC-09 && python3 PRD/run_acceptance.py
```

## 사람 확인 항목

- [!] H1: Antigravity 앱(IDE)을 열어 MCP 도구 목록에 agent-galaxy가 보이는지 본다(가정 A-08).
- [!] H2: 새 사용자 관점에서 `agent-galaxy setup phone` 안내 문구를 실제 갤럭시 화면과 대조해 읽는다(단계 이름·메뉴 위치).
- [!] H3: 범위 밖으로 미룸: git 히스토리의 legacy-python 정리 (근거: 01_PRD.md §6 안 만드는 것).

## 보호 산출물

골이 바꾸면 안 되는 파일이다(원본 계획·기록·해시 파일 등). 증인(VERIFY.md)이 검사를 돌리기 전과 후에 sha256을 재서 하나라도 바뀌면 critical로 거절한다. 실행 중에 몰래 고쳐 쓰는 것(런타임 훼손)도 잡는다. 경로는 레포 루트 기준이다.

- `PRD/01_PRD.md` — 요구사항 원본
- `PRD/acceptance.json` — 완료 계약(passes·evidence만 변경 가능하므로 증인 검사 대상에서는 기준 문장 비교만)
- `NOTICE.md` — 제3자 라이선스 고지
- `LICENSE` — 라이선스

## 완료 기준 매핑

| PRD 완료 기준 | 확인 방법 (명령 또는 사람 확인) | acceptance.json id |
| --- | --- | --- |
| AC-01.1 Given `claude` CLI가 있는 맥, When `agent-galaxy setup claude`, Then 플러그인 마켓·설치 단계가 실행되고 결과 JSON에 단계별 `ok`가 있다. | `agent-galaxy setup claude --no-phone \| python3 -c "import json,sys;d=json.load(sys.stdin);s=d['steps'];assert any('plugin' in x['name'] for x in s) and all(x['ok'] for x in s if 'plugin' in x['name']),s"` | AC-01.1 |
| AC-01.2 Given `~/.cargo/bin`이 PATH에 없음, When setup, Then 실패 항목과 고치는 한 줄(셸 설정 추가 명령)을 보여 준다. | `env PATH=/usr/bin:/bin:/usr/sbin:/sbin $HOME/.cargo/bin/agent-galaxy setup claude --no-phone --dry-run \| grep -q 'cargo/bin'` | AC-01.2 |
| AC-01.3 Given 폰 미연결, When setup, Then F-02 연결 안내로 이어진다(대화형) 또는 `--no-phone`이면 건너뛴다. | `cargo test --workspace --release setup_phone_skip -- --nocapture` | AC-01.3 |
| AC-01.4 Given Codex·Antigravity 설치된 맥, When `setup all`, Then 세 에이전트 각각 MCP·스킬이 잡혔는지 확인 결과를 표로 낸다(`codex mcp list`, mcp_config.json 파싱). | `agent-galaxy setup all --no-phone \| python3 -c "import json,sys;d=json.load(sys.stdin);h={x['harness'] for x in d['harnesses']};assert {'claude','codex','antigravity'}<=h,h"` | AC-01.4 |
| AC-02.1 Given 기기 없음, When `setup phone`, Then 개발자 옵션·디버깅 켜는 단계가 번호 순으로 출력되고 단계마다 adb로 확인한다. | `cargo test --workspace --release setup_phone_guide_steps -- --nocapture` | AC-02.1 |
| AC-02.2 Given 무선 선택, When IP:포트와 페어링 코드를 하나씩 입력, Then `adb pair`·`connect` 후 `status` 성공을 보여 준다(코드는 로그·감사에 남기지 않음). | `cargo test --workspace --release setup_phone_pair_redacts_code -- --nocapture` | AC-02.2 |
| AC-02.3 Given 연결 성공, When 마지막 단계, Then `connect keep`·`stay-awake on` 적용 여부와 충전기 연결 권장(충전 안 하면 잠김)을 안내한다. | `cargo test --workspace --release setup_phone_final_advice -- --nocapture` | AC-02.3 |
| AC-02.4 라우터 스킬 connect 갈래가 이 명령을 첫 안내로 쓴다. | `grep -q 'setup phone' plugin/agent-galaxy/skills/agent-galaxy/references/connect.md` | AC-02.4 |
| AC-03.1 Given 잠긴 폰, When `agent-galaxy ready`, Then `ready:false`, blocker `LOCKED`와 "폰 잠금을 풀어 주세요". | `cargo test --workspace --release ready_locked_blocker -- --nocapture` | AC-03.1 |
| AC-03.2 Given 충전 안 함, When ready, Then `ready:true`여도 warning `NOT_CHARGING`("1~2분 뒤 잠길 수 있음"). | `cargo test --workspace --release ready_not_charging_warning -- --nocapture` | AC-03.2 |
| AC-03.3 SDK `android.ready({grounding:true})`가 같은 결과를 돌려주고, `android.ready({throw:true})`는 blocker가 있으면 예외. | `cargo test --workspace --release sdk_ready -- --nocapture` | AC-03.3 |
| AC-04.1 라우터 스킬에서 앱 이름이 나오면 apps.md를 읽도록 연결된다. | `grep -q 'references/apps.md' plugin/agent-galaxy/skills/agent-galaxy/SKILL.md` | AC-04.1 |
| AC-04.2 항목마다 실측 날짜·기기와 성공 신호가 있다. | `python3 -c "import re;t=open('plugin/agent-galaxy/skills/agent-galaxy/references/apps.md').read();s=[x for x in re.split(r'^## ',t,flags=re.M)[1:]];assert len(s)>=6 and all(re.search(r'20\d\d-\d\d-\d\d',x) and '성공 신호' in x for x in s),len(s)"` | AC-04.2 |
| AC-05.1 `script --file workflows/youtube-search.js --args …`가 `--code "$(cat …)"`와 같은 결과. | `cargo test --workspace --release script_file_equals_code -- --nocapture` | AC-05.1 |
| AC-05.2 `script --save x-search --file …` 후 `script --list`에 보이고 `--name x-search`로 실행된다. | `cargo test --workspace --release script_save_list_run -- --nocapture` | AC-05.2 |
| AC-05.3 기존 `~/Library/Application Support/agent-galaxy/scripts`도 계속 읽는다(호환). | `cargo test --workspace --release workflows_legacy_dir_compat -- --nocapture` | AC-05.3 |
| AC-06.1 `verified` 없는 스크립트 실행 결과에 `warnings: ["UNVERIFIED_RESULT"]`. | `cargo test --workspace --release unverified_result_warning -- --nocapture` | AC-06.1 |
| AC-06.2 `x-search-latest`가 실제로 선택된 탭(최신/인기)을 `evidence`에 남긴다. | `grep -q 'evidence' workflows/x-search-latest.js && grep -q 'selected_tab' workflows/x-search-latest.js` | AC-06.2 |
| AC-07.1 `claude plugin validate`(또는 동등 검사)가 통과하고 `/plugin marketplace add axwith/agent-galaxy` → install로 스킬·MCP가 잡힌다. | `claude plugin validate plugin/agent-galaxy && claude plugin validate .` | AC-07.1 |
| AC-07.2 조작 호출 4회째에 권유 문구가 주입되고, `script` 호출 뒤 카운터가 0으로 돌아간다(훅 단위 시험). | `python3 plugin/agent-galaxy/hooks/codemode_nudge.py --selftest` | AC-07.2 |
| AC-07.3 이 맥의 기존 `~/.claude/skills/agent-galaxy`·user MCP 등록과 중복되지 않게 정리 안내/처리. | `test ! -d $HOME/.claude/skills/agent-galaxy -o -L $HOME/.claude/skills/agent-galaxy && ! claude mcp get agent-galaxy -s user >/dev/null 2>&1` | AC-07.3 |
| AC-07.4 Codex에서 `codex plugin marketplace add axwith/agent-galaxy` → add 후 스킬·MCP가 잡히고 같은 훅 스크립트가 권유를 낸다. | `python3 -c "import json;p=json.load(open('plugin/agent-galaxy/.codex-plugin/plugin.json'));assert p['skills'] and p['mcpServers'] and p['hooks']" && codex mcp list \| grep -q agent-galaxy` | AC-07.4 |
| AC-08.1 각 조건 3회 이상, 표와 원자료(JSON) 저장. | `python3 -c "import json,glob;r=[json.load(open(f)) for f in glob.glob('docs/eval-codemode-hook/*.json')];c={x['condition'] for x in r};assert {'hook','nohook'}<=c and all(sum(1 for x in r if x['condition']==k)>=3 for k in c)" && test -f docs/eval-codemode-hook.md` | AC-08.1 |
| AC-08.2 결론은 측정값만으로 쓴다(개선 없음도 결론). | `grep -q '측정' docs/eval-codemode-hook.md && grep -qE '[0-9]+(\.[0-9]+)?(초\|회)' docs/eval-codemode-hook.md` | AC-08.2 |
| AC-09.1 GitHub main 최신 커밋에 위 기능 포함, `cargo install --git …`로 깨끗한 설치 성공(임시 CARGO_HOME). | `test "$(git rev-parse HEAD)" = "$(git ls-remote origin refs/heads/main \| cut -f1)" && CARGO_HOME=$(mktemp -d) cargo install --git https://github.com/axwith/agent-galaxy agent-galaxy --root $(mktemp -d)` | AC-09.1 |
| AC-09.2 이 맥에서 `agent-galaxy setup claude --no-phone`이 전부 ok. | `agent-galaxy setup claude --no-phone \| python3 -c "import json,sys;d=json.load(sys.stdin);assert all(x['ok'] for x in d['steps']),d"` | AC-09.2 |
| AC-10.1 Given 데몬도 MCP 서버도 안 떠 있음, When `ready`, Then warning `NO_RESIDENT`("데몬 또는 MCP로 쓰면 관찰이 약 2배 빠름")와 `agent-galaxy daemon start` 안내. 플러그인 경로(MCP)는 서버 프로세스가 상주라 해당 없음. | `cargo test --workspace --release ready_no_resident_warning -- --nocapture` | AC-10.1 |
| AC-10.2 로컬 그라운딩 직렬화: 한 프로세스(MCP·데몬·script)에서 동시에 `locate`가 와도 로컬 모델 서버에는 하나씩 보낸다(클라우드 모델은 동시 허용). 시험: 같은 화면 대상 3개를 동시에 호출한 결과가 순차 결과와 같다. | `cargo test --workspace --release grounding_local_serialized -- --nocapture` | AC-10.2 |
| AC-10.3 observe에서 캡처와 트리를 실제로 병렬 실행하고, A53 데몬 기준 observe 중앙값을 전후로 재 문서에 남긴다(목표 0.99초 미만, 측정으로 판정). | `cargo test --workspace --release observe_capture_tree_parallel -- --nocapture && grep -q 'observe' docs/bench-speed.md` | AC-10.3 |
| AC-10.4 SDK `android.locateMany(["설명1","설명2",…])`: 한 번 캡처한 화면에서 여러 대상을 찾는다. 클라우드 모델이면 한 번의 묶음 질의, 로컬이면 순차. 결과마다 `element`(그 좌표의 AX 요소)를 붙인다. | `cargo test --workspace --release sdk_locate_many -- --nocapture` | AC-10.4 |
| AC-10.5 데몬 `stop`·비정상 종료 뒤 폰에 남은 `AgentHelper` 프로세스를 다음 시작 때 정리한다. 재현: 12-08 22시간 된 고아 헬퍼가 UiAutomation을 잡아 `read`가 `UIAUTOMATION_CONFLICT`로 실패. | `cargo test --workspace --release stale_helper_cleanup -- --nocapture` | AC-10.5 |
| AC-10.6 실행 경로 4종(모델로 찾기·선택자·인텐트·저장 좌표 재생)의 A53 작업 시간을 `phone_bench.py control`로 재 문서에 남긴다(잠금 해제 상태 필요). | `grep -qE '선택자\|인텐트\|좌표\|모델' docs/bench-speed.md && test -f docs/bench-speed/control.json` | AC-10.6 |
| AC-11.1 같은 이름이면 사용자 보관함 스크립트가 내장 스크립트보다 먼저 실행된다(지금은 내장이 이김 — `scripting.rs` `list_scripts`·`find_script`). 출처 iph `src/script.rs:57-79`. | `cargo test --workspace --release script_user_overrides_builtin -- --nocapture` | AC-11.1 |
| AC-11.2 `script --list`의 사용자 스크립트 설명이 파일 첫 줄 주석에서 나온다. 출처 iph `src/script.rs:48-56`. | `cargo test --workspace --release script_first_line_description -- --nocapture` | AC-11.2 |
| AC-11.3 CLI·데몬이 빌드 식별자(실행 파일 크기·수정 시각)를 맞춰 보고, 다르면 옛 데몬을 쓰지 않고 다시 띄우라고 알린다. 출처 iph `src/daemon.rs:38-53`. | `cargo test --workspace --release daemon_build_stamp_mismatch -- --nocapture` | AC-11.3 |
| AC-11.4 조작 명령을 쓸 때 데몬이 없으면 CLI가 데몬을 스스로 띄우고(끄기 옵션 있음), 데몬은 30분 동안 요청이 없으면 스스로 끝난다(녹화 중이면 유지). 출처 iph `src/client.rs:114-120`, `src/daemon.rs:245-263`. | `cargo test --workspace --release daemon_autostart_and_idle_exit -- --nocapture` | AC-11.4 |
| AC-11.5 `ready`·`doctor`의 점검 항목마다 `required`·`status`(ok/fail/warn/skipped)·`user_action`이 있고 필수 항목이 모두 ok일 때만 `ready:true`. 출처 iph `src/doctor.rs:44-58`, `:658`. | `cargo test --workspace --release ready_items_have_user_action -- --nocapture` | AC-11.5 |
| AC-11.6 글자 입력 결과에 `value_before`·`value_changed`(true/false/null)·`warning`이 있고, 경고가 있으면 `--submit`의 Enter를 보내지 않는다. 출처 iph `src/actions.rs:235-238`. | `cargo test --workspace --release type_reports_value_change -- --nocapture` | AC-11.6 |
| AC-11.7 탭이 화면을 바꾸면 기본으로 바뀐 화면(요소 목록)을 결과에 담아 돌려주고, `no_wait`로 끌 수 있다(최대 2.5초 변화 대기). 출처 iph `src/actions.rs:43-45`. | `cargo test --workspace --release tap_returns_changed_screen -- --nocapture` | AC-11.7 |
| AC-11.8 스킬 flow 문서에 "새 워크플로는 세 번 연속 통과해야 저장"과 "화면의 개인 정보(메시지·계좌)를 스크립트·보관함에 옮기지 않는다"가 있다. 출처 iph `skills/iph/SKILL.md:56`, `:64`. | `grep -q '세 번' plugin/agent-galaxy/skills/agent-galaxy/references/flow.md && grep -q '개인 정보' plugin/agent-galaxy/skills/agent-galaxy/references/flow.md` | AC-11.8 |

완료 여부는 이 표에 적지 않는다. 작업 상태는 PLAN.md, 기준 통과 여부는 `acceptance.json`이 정본이다.

## 완료 계약 (acceptance.json)

이 폴더의 `acceptance.json`은 완료 기준을 기계가 읽을 수 있게 적은 파일이다. 규칙:

- 해당 항목의 `check_command`를 실제로 실행해 통과한 뒤에만 `passes`를 `true`로 바꾸고, `evidence`에 출력 요약·종료 코드·실행 시각을 적는다.
- 바꿀 수 있는 칸은 `passes`와 `evidence` 둘뿐이다. `id`·`criterion`·`check_command`를 고치거나 항목을 지우지 않는다.
- 나중에 같은 명령이 실패하면 `passes`를 다시 `false`로 돌리고 `evidence`에 실패를 적는다.
- 실기기(폰)가 필요한 항목은 폰이 잠겨 있으면 `agent-galaxy ready` 출력(LOCKED)을 evidence에 적고 `passes:false`로 둔 채 다른 항목을 먼저 한다.

## 완료로 보지 않는 조건

- 필수 검증이 하나라도 실패했거나, 그 출력·종료 코드가 대화와 위 표에 없음
- `acceptance.json`의 기준·명령을 고쳤거나 항목을 지움
- 검증을 통과시키려고 테스트를 지우거나 건너뜀
- 테스트 이름만 맞춘 빈 테스트(실제 동작을 확인하지 않는 `assert!(true)` 류)로 통과시킴
- 실기기 측정값을 실행 없이 적음
- 그 밖의 금지는 RECOVERY.md의 scope 잠금을 따른다.

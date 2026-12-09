# agent-galaxy 에이전트 하네스 -- PRD

## 1. 제품 개요

agent-galaxy(Rust CLI·MCP, 안드로이드 폰 조작)를 설치한 사람이 Claude Code에서 "폰에서 ~ 해줘"라고 말하면, 에이전트가 **연결·준비 점검 → 작업 전체를 스크립트로 설계 → 한 번에 실행 → 결과 검증**까지 막힘 없이 해내도록 하는 하네스. 설치 한 줄, 폰 연결 안내, 준비 점검, 앱별 요령, 워크플로 보관함, 코드 모드 유도 훅을 묶어 Claude Code·Codex 플러그인과 Antigravity 설정으로 배포한다.

근거(2026-12-07~08 실사용 세션 실측):
- 에이전트가 한 단계씩 조작해 단계당 10~20초 지연 → 촬영 불가 수준.
- 폰 상태로 막힘: 충전기 분리 시 1~2분 내 잠금(하루 4회 `LOCKED`), 무선 디버깅 포트 변경, 같은 폰 이중 등록.
- 트리가 비는 앱: 유튜브 메타데이터, 삼성 시계 시작 버튼, 크롬 웹 내용(접근성 서비스 없을 때) → `--find`·CDP로 우회.
- 오인: X '최신'이 '인기'로 리다이렉트, 쇼츠 재생 판정 실패, UI-Venus가 없는 대상에도 좌표 반환.
- 환경: `~/.cargo/bin` PATH 누락, Python SSL·Cloudflare UA 차단, Venus 서버 Metal 오류.

## 2. 사용자

- 1차: Claude Code·Codex·Antigravity로 일하는 개발자·크리에이터. 자기 갤럭시(안드로이드 11+)를 맥에 연결해 에이전트에게 폰 작업을 맡긴다.
- 2차: 오너 본인(갤럭시 A53) — 데모·자동화 작업.

### 사용자 시나리오
1. 설치: `cargo install --git …` → `agent-galaxy setup claude` → 안내대로 폰 디버깅 연결 → 점검 통과.
2. 사용: 아무 프로젝트에서 "폰에서 X 검색해서 글 10개 문서로 정리해줘" → 에이전트가 준비 점검 후 워크플로 스크립트를 찾거나 짜서 한 번에 실행, 결과와 검증 여부를 보고.
3. 재사용: 성공한 스크립트를 보관함에 저장 → 다음엔 `script --name x-to-docs`로 바로.

## 3. 핵심 기능

### F-01 설치 명령 `agent-galaxy setup <claude|codex|antigravity|all>`
설치 직후 한 번 실행해 에이전트 연동과 환경을 맞춘다. claude: `claude plugin marketplace add`+install. codex: `codex plugin marketplace add`+`codex plugin add`. antigravity: `~/.gemini/antigravity{,-ide,-cli}/mcp_config.json`에 MCP 병합(기존 항목 보존·백업) + `skills/agent-galaxy` 연결. CLI가 없으면 정확한 명령 출력. 공통 점검, PATH 점검(`~/.cargo/bin`), adb 존재, UI-Venus 서버 상태, 폰 연결 상태, 마지막에 통과/실패 표.
- [ ] AC-01.1 Given `claude` CLI가 있는 맥, When `agent-galaxy setup claude`, Then 플러그인 마켓·설치 단계가 실행되고 결과 JSON에 단계별 `ok`가 있다.
- [ ] AC-01.2 Given `~/.cargo/bin`이 PATH에 없음, When setup, Then 실패 항목과 고치는 한 줄(셸 설정 추가 명령)을 보여 준다.
- [ ] AC-01.4 Given Codex·Antigravity 설치된 맥, When `setup all`, Then 세 에이전트 각각 MCP·스킬이 잡혔는지 확인 결과를 표로 낸다(`codex mcp list`, mcp_config.json 파싱).
- [ ] AC-01.3 Given 폰 미연결, When setup, Then F-02 연결 안내로 이어진다(대화형) 또는 `--no-phone`이면 건너뛴다.

### F-02 폰 디버깅 연결 안내 `agent-galaxy setup phone`
개발자 옵션 켜기(빌드 번호 7번) → USB 디버깅 또는 무선 디버깅 → 페어링 코드 입력 → 연결 → 고정 포트(`connect keep`) → 충전 중 화면 유지(`stay-awake on`)까지 **문답형**으로 하나씩 안내하고 각 단계를 실측 확인한다. 기기 화면 문구는 삼성 One UI 한국어 기준.
- [ ] AC-02.1 Given 기기 없음, When `setup phone`, Then 개발자 옵션·디버깅 켜는 단계가 번호 순으로 출력되고 단계마다 adb로 확인한다.
- [ ] AC-02.2 Given 무선 선택, When IP:포트와 페어링 코드를 하나씩 입력, Then `adb pair`·`connect` 후 `status` 성공을 보여 준다(코드는 로그·감사에 남기지 않음).
- [ ] AC-02.3 Given 연결 성공, When 마지막 단계, Then `connect keep`·`stay-awake on` 적용 여부와 충전기 연결 권장(충전 안 하면 잠김)을 안내한다.
- [ ] AC-02.4 라우터 스킬 connect 갈래가 이 명령을 첫 안내로 쓴다.

### F-03 준비 점검 `android.ready()` / `agent-galaxy ready`
잠금·화면 켜짐·충전·연결·일시정지·UI-Venus 서버(선택)를 한 번에 보고 `{ready, blockers[{code, human_action}]}`를 낸다. 스크립트 시작부에 쓰면 막혔을 때 사람에게 할 일 한 줄만 반환한다.
- [ ] AC-03.1 Given 잠긴 폰, When `agent-galaxy ready`, Then `ready:false`, blocker `LOCKED`와 "폰 잠금을 풀어 주세요".
- [ ] AC-03.2 Given 충전 안 함, When ready, Then `ready:true`여도 warning `NOT_CHARGING`("1~2분 뒤 잠길 수 있음").
- [ ] AC-03.3 SDK `android.ready({grounding:true})`가 같은 결과를 돌려주고, `android.ready({throw:true})`는 blocker가 있으면 예외.

### F-04 앱별 요령 `references/apps.md`
실측된 앱별 경로: 유튜브(검색 딥링크·필터 sp 값, 쇼츠 판정), X(로그인 필요, 웹 트리 비면 크롬 CDP, 최신 탭 확인), 크롬(웹 트리 빔 증상·CDP 포워드), 삼성 시계(`--find`), 구글 문서(gws로 만들고 폰에서 열기), 설정(검색 패키지). 각 항목에 "확인할 성공 신호".
- [ ] AC-04.1 라우터 스킬에서 앱 이름이 나오면 apps.md를 읽도록 연결된다.
- [ ] AC-04.2 항목마다 실측 날짜·기기와 성공 신호가 있다.

### F-05 워크플로 보관함 `script --file` · `--save` · `--name`
보관함 경로를 `~/.config/agent-galaxy/workflows/`로 통일(맥 포함)하고, `--file PATH` 실행, `--save NAME`으로 보관, `--name`·`--list`가 보관함과 저장소 예제를 읽는다. 각 워크플로는 머리 주석에 설명·args·성공 신호를 둔다.
- [ ] AC-05.1 `script --file workflows/youtube-search.js --args …`가 `--code "$(cat …)"`와 같은 결과.
- [ ] AC-05.2 `script --save x-search --file …` 후 `script --list`에 보이고 `--name x-search`로 실행된다.
- [ ] AC-05.3 기존 `~/Library/Application Support/agent-galaxy/scripts`도 계속 읽는다(호환).

### F-06 검증 필드 틀 `verified`
워크플로 결과는 `{ok, verified, evidence, steps}`를 기본으로 하고, `verified`가 없으면 러너가 `unverified` 경고를 붙인다. 예제 워크플로 3개를 이 틀로 고친다(X는 탭 상태 확인, 유튜브는 재생 판정 수정).
- [ ] AC-06.1 `verified` 없는 스크립트 실행 결과에 `warnings: ["UNVERIFIED_RESULT"]`.
- [ ] AC-06.2 `x-search-latest`가 실제로 선택된 탭(최신/인기)을 `evidence`에 남긴다.

### F-07 에이전트 플러그인 묶음 (이 저장소가 마켓)
한 플러그인 폴더 `plugin/agent-galaxy/`(스킬·`.mcp.json`·훅 스크립트)를 세 하네스가 공유한다. Claude: `.claude-plugin/marketplace.json`+`plugin.json`+`hooks/hooks.json`. Codex: `.agents/plugins/marketplace.json`+`.codex-plugin/plugin.json`(skills·mcpServers·hooks). Antigravity: 훅 체계 없음 → MCP instructions + 스킬로만 코드 모드 유도. 훅: 같은 세션에서 agent-galaxy 조작 도구(act·tap·swipe·type 등 MCP 또는 CLI Bash 호출)가 `script` 없이 연속 3회를 넘으면 "남은 단계를 script 하나로" 권유를 컨텍스트에 넣는다(차단 없음).
- [ ] AC-07.1 `claude plugin validate`(또는 동등 검사)가 통과하고 `/plugin marketplace add axwith/agent-galaxy` → install로 스킬·MCP가 잡힌다.
- [ ] AC-07.2 조작 호출 4회째에 권유 문구가 주입되고, `script` 호출 뒤 카운터가 0으로 돌아간다(훅 단위 시험).
- [ ] AC-07.4 Codex에서 `codex plugin marketplace add axwith/agent-galaxy` → add 후 스킬·MCP가 잡히고 같은 훅 스크립트가 권유를 낸다.
- [ ] AC-07.3 이 맥의 기존 `~/.claude/skills/agent-galaxy`·user MCP 등록과 중복되지 않게 정리 안내/처리.

### F-08 훅 유무 비교 시험
같은 작업(예: "폰에서 유튜브 'Claude Code' 검색해서 첫 영상 열고 제목 알려줘")을 훅 있음/없음 각 N회 `claude -p`로 돌려 도구 호출 수·조작 호출 수·`script` 사용 여부·벽시계를 비교하고 `docs/eval-codemode-hook.md`에 남긴다.
- [ ] AC-08.1 각 조건 3회 이상, 표와 원자료(JSON) 저장.
- [ ] AC-08.2 결론은 측정값만으로 쓴다(개선 없음도 결론).

### F-09 배포
main·rust 푸시, 이 맥 `cargo install`, 플러그인 설치, README 설치 절 갱신.
- [ ] AC-09.1 GitHub main 최신 커밋에 위 기능 포함, `cargo install --git …`로 깨끗한 설치 성공(임시 CARGO_HOME).
- [ ] AC-09.2 이 맥에서 `agent-galaxy setup claude --no-phone`이 전부 ok.

### F-10 속도 — 상주 실행·관찰 겹치기·그라운딩 묶음 (2026-12-08~09 A53 실측 추가, 오너 지시)
근거: `~/github-analyzer/RESEARCH/phone-agent-speedup_20261207/outputs/01_a53_measurements.md`. A53 무선 ADB·잠금 화면 중앙값으로, CLI 단발은 read 2.01초·observe 2.29초, 데몬을 켜면 read 0.66초·observe 0.99초였다. 캡처는 어느 쪽이든 0.40초였다. observe 0.99초는 캡처와 트리를 거의 더한 값이다. 같은 화면 대상 3개를 Haiku에 묶어 물으면 95.8%·5.94초, 하나씩 순차로 물으면 87.5%·27.79초였다(오프라인 72문항). 로컬 UI-Venus 서버는 동시 요청에서 같은 입력의 답이 18개 중 9개 바뀌었다(순차 반복은 6/6 동일).
- [ ] AC-10.1 Given 데몬도 MCP 서버도 안 떠 있음, When `ready`, Then warning `NO_RESIDENT`("데몬 또는 MCP로 쓰면 관찰이 약 2배 빠름")와 `agent-galaxy daemon start` 안내. 플러그인 경로(MCP)는 서버 프로세스가 상주라 해당 없음.
- [ ] AC-10.2 로컬 그라운딩 직렬화: 한 프로세스(MCP·데몬·script)에서 동시에 `locate`가 와도 로컬 모델 서버에는 하나씩 보낸다(클라우드 모델은 동시 허용). 시험: 같은 화면 대상 3개를 동시에 호출한 결과가 순차 결과와 같다.
- [ ] AC-10.3 observe에서 캡처와 트리를 실제로 병렬 실행하고, A53 데몬 기준 observe 중앙값을 전후로 재 문서에 남긴다(목표 0.99초 미만, 측정으로 판정).
- [ ] AC-10.4 SDK `android.locateMany(["설명1","설명2",…])`: 한 번 캡처한 화면에서 여러 대상을 찾는다. 클라우드 모델이면 한 번의 묶음 질의, 로컬이면 순차. 결과마다 `element`(그 좌표의 AX 요소)를 붙인다.
- [ ] AC-10.5 데몬 `stop`·비정상 종료 뒤 폰에 남은 `AgentHelper` 프로세스를 다음 시작 때 정리한다. 재현: 12-08 22시간 된 고아 헬퍼가 UiAutomation을 잡아 `read`가 `UIAUTOMATION_CONFLICT`로 실패.
- [ ] AC-10.6 실행 경로 4종(모델로 찾기·선택자·인텐트·저장 좌표 재생)의 A53 작업 시간을 `phone_bench.py control`로 재 문서에 남긴다(잠금 해제 상태 필요).

### F-11 iphone-cli에서 가져온 것 (2026-12-09 오너 지시, MIT)
근거: `~/github-analyzer/30-analysis/_compare/iphone-cli_vs_agent-galaxy.md`(iphone-cli 55c4064 판독, 실행 확인 전). 옮긴 코드가 있으면 NOTICE.md에 iphone-cli MIT 고지를 더한다.
- [ ] AC-11.1 같은 이름이면 사용자 보관함 스크립트가 내장 스크립트보다 먼저 실행된다(지금은 내장이 이김 — `scripting.rs` `list_scripts`·`find_script`). 출처 iph `src/script.rs:57-79`.
- [ ] AC-11.2 `script --list`의 사용자 스크립트 설명이 파일 첫 줄 주석에서 나온다. 출처 iph `src/script.rs:48-56`.
- [ ] AC-11.3 CLI·데몬이 빌드 식별자(실행 파일 크기·수정 시각)를 맞춰 보고, 다르면 옛 데몬을 쓰지 않고 다시 띄우라고 알린다. 출처 iph `src/daemon.rs:38-53`.
- [ ] AC-11.4 조작 명령을 쓸 때 데몬이 없으면 CLI가 데몬을 스스로 띄우고(끄기 옵션 있음), 데몬은 30분 동안 요청이 없으면 스스로 끝난다(녹화 중이면 유지). 출처 iph `src/client.rs:114-120`, `src/daemon.rs:245-263`.
- [ ] AC-11.5 `ready`·`doctor`의 점검 항목마다 `required`·`status`(ok/fail/warn/skipped)·`user_action`이 있고 필수 항목이 모두 ok일 때만 `ready:true`. 출처 iph `src/doctor.rs:44-58`, `:658`.
- [ ] AC-11.6 글자 입력 결과에 `value_before`·`value_changed`(true/false/null)·`warning`이 있고, 경고가 있으면 `--submit`의 Enter를 보내지 않는다. 출처 iph `src/actions.rs:235-238`.
- [ ] AC-11.7 탭이 화면을 바꾸면 기본으로 바뀐 화면(요소 목록)을 결과에 담아 돌려주고, `no_wait`로 끌 수 있다(최대 2.5초 변화 대기). 출처 iph `src/actions.rs:43-45`.
- [ ] AC-11.8 스킬 flow 문서에 "새 워크플로는 세 번 연속 통과해야 저장"과 "화면의 개인 정보(메시지·계좌)를 스크립트·보관함에 옮기지 않는다"가 있다. 출처 iph `skills/iph/SKILL.md:56`, `:64`.

미룸(이번 골 밖): 체크섬 검증 설치 스크립트(릴리스 파일이 아직 없음), 클립보드 되돌리기 전 사용자 복사 확인(헬퍼 읽기 신뢰도 실측 먼저), 잠금 두 신호(d9c9348이 키가드 신호를 이미 사용), 상태 복원 기록(pause는 파일로 유지 중).

## 4. 사용자 흐름

```
설치(cargo) → setup claude ─┬─ 플러그인/PATH/adb/모델 점검
                            └─ setup phone(문답형) → 연결·keep·stay-awake
작업 요청 → 스킬 라우터 → ready() → 보관함 검색(--list) → 있으면 --name / 없으면 짜서 --file
        → 실행 → verified 확인 → 성공 시 --save 제안
```

## 5. 성공 기준

- 새 맥에서 설치~첫 작업 성공까지 사람 개입이 "폰 화면에서 디버깅 켜기·코드 입력" 외에 없다.
- 비교 시험에서 훅 있음 조건의 단계별 조작 호출 수가 없음 조건보다 적다(측정으로 판정).
- 예제 워크플로 3개가 실기기에서 `verified:true`.

## 6. 안 만드는 것

- Antigravity용 훅(체계 미확인 — MCP instructions·스킬로 대체).
- 단계별 조작 차단(권유만).
- git 히스토리의 legacy-python 정리(별도 결정 대기).
- 폰 쪽 앱 설치(Shizuku 등).

## 8. 오류·예외

- 잠금·생체 인증: 대신 풀지 않는다. `ready`가 사람 할 일을 한 줄로.
- 페어링 코드·IP는 감사 로그·출력 JSON에 남기지 않는다(코드는 `<REDACTED>`).
- `claude` CLI 없음: setup이 명령만 출력.

## 9. 비기능·보안

- 훅은 로컬 파일 하나에 세션별 카운터만 저장(내용·좌표 저장 안 함), 실패해도 도구 실행을 막지 않는다(fail-open).
- 플러그인 `.mcp.json`은 `agent-galaxy-mcp --allow-control`을 기본으로 하되 README에 읽기 전용 실행법 병기.

## 가정 원장

| # | 가정 | 등급 | 근거 | 영향 문서 | 영향 | 불확실성 | 점수 | 카드 선정 | 확인 방법 | 상태 |
|---|---|---|---|---|---|---|---|---|---|---|
| A-01 | setup이 `claude plugin marketplace add`/`install` CLI를 호출해 자동 설치 | non-blocking | Claude Code CLI 플러그인 명령 존재(사용 중 버전) | 01 F-01, 04 | 2 | 2 | 4 | 카드 Q3 | 실행 시험 | 미확인 |
| A-02 | 보관함 경로를 맥에서도 `~/.config/agent-galaxy/workflows`로(기존 Application Support는 읽기 호환) | non-blocking | 발견성·리눅스와 동일 | 01 F-05, 02 | 2 | 2 | 4 | 카드 Q4 | 오너 확인 | 확인(12-09 카드) |
| A-03 | 훅 카운트 대상 = MCP `act`류 + Bash의 `agent-galaxy (tap|swipe|type|key|fill|scroll|back|home|launch)` | non-blocking | 이번 세션에서 둘 다 사용 | 01 F-07, 02 | 2 | 1 | 2 | 후보 밖(점수 2) | 훅 단위 시험 | 기본값 |
| A-04 | 비교 시험은 `claude -p` 헤드리스, 같은 모델, 조건별 3회, 폰 잠금 해제·충전 상태 | non-blocking | 재현 가능한 최소 표본 | 01 F-08, 03 | 2 | 2 | 4 | 후보 | 오너가 폰 준비 | 확인(12-09 카드) |
| A-05 | 이 맥의 기존 user 스킬·user MCP 등록은 플러그인 설치 후 제거(중복 방지) | non-blocking | 같은 이름 스킬 두 개면 라우팅 혼선 | 01 F-07 | 2 | 1 | 2 | 후보 밖 | 설치 후 확인 | 기본값 |
| A-06 | 디버깅 연결 안내 문구는 삼성 One UI 한국어 기준, 다른 제조사는 일반 문구 병기 | non-blocking | 사용자 기기 갤럭시 | 01 F-02 | 1 | 1 | 1 | 후보 밖 | — | 기본값 |
| A-08 | Antigravity는 훅이 없고 MCP(mcp_config.json)·스킬 폴더만 쓴다 — IDE·CLI·기본 세 위치 모두 적용 | non-blocking | 이 맥 ~/.gemini 구조 실측(12-09), 공식 문서 미확인 | 01 F-01·F-07 | 2 | 2 | 4 | 후보 | 설치 후 Antigravity에서 도구 목록 확인 | 미확인 |
| A-09 | 비교 시험(F-08)은 Claude Code에서만, Codex·Antigravity는 설치·도구 인식만 확인 | non-blocking | 시험 비용 | 01 F-08 | 1 | 1 | 1 | 후보 밖 | — | 기본값 |
| A-07 | 짧은 경로 아님(기능 9개) → 5문서 | non-blocking | 규칙 | README | 1 | 1 | 1 | 후보 밖 | — | 기본값 |

## 미결 질문

- (없음 — 배포 경로·훅 강도는 2026-12-09 카드, Codex·Antigravity 포함은 같은 날 오너 추가 지시로 확정)

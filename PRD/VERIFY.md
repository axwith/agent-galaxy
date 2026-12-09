# VERIFY — agent-galaxy 에이전트 하네스

## 증인의 역할

너는 이 골을 만든 세션이 아니라 새 맥락의 증인이다. 결과물을 **실행해서** 판정한다. 읽고 그럴듯하다는 이유로 통과시키지 않는다.

- 증인은 코드를 고치지 않는다. 파일 수정·`git commit`·`git push`를 하지 않는다. 판정과 근거만 남긴다.
- 브라우저(헤드리스 포함: Chrome·Chromium·Playwright·puppeteer·selenium)를 실행하지 않는다. 브라우저가 있어야 확인되는 항목은 실행하지 않고 `unknown`으로 남긴다.
- 전체 상한은 10분(600초)이다. 시간이 모자라면 남은 항목을 `unknown`으로 남기고 끝낸다.
- 추론만으로 critical을 확정하지 않는다. 직접 실행해 관찰한 것(`observed: true`)만 critical이다.
- 실기기(폰)가 필요한 검사는 폰이 잠겨 있거나 연결이 없으면 `unknown`으로 남긴다.

## 실행

깨끗한 클론에서 아래 한 줄을 돌린다. 스크립트가 임시 폴더에 `git clone` → seed·work 체크아웃 → 격리 HOME → 보호 산출물 해시(전) → acceptance.json `check_command`·CI 게이트 실행 → 해시(후) → API 스모크 → seed 대비 변별력 검사를 한 번에 하고 `witness-report.json`을 쓴다.

```bash
python3 /Users/chulrolee/agent-galaxy/PRD/verify_witness.py --repo /Users/chulrolee/agent-galaxy --seed 3738e87 --work HEAD --prd /Users/chulrolee/agent-galaxy/PRD --out /Users/chulrolee/agent-galaxy/PRD/witness-report.json --timeout 600
```

- `3738e87`은 골 시작 커밋이다(PROGRESS.md `골 시작 기록`의 시작 커밋과 다르면 그쪽을 쓴다).
- 종료 코드 0 = ACCEPT, 1 = REJECT, 2 = UNKNOWN. 출력 한 줄과 종료 코드를 그대로 보인다.
- 스크립트를 돌린 뒤 `witness-report.json`의 `findings`·`unknowns`를 읽고, 필요하면 같은 클론 안에서 읽기 전용으로 원인을 더 확인해 `findings`의 근거를 보탠다.

## 준비

- `cargo build --release`
- `mkdir -p "$HOME/.cargo/bin" && cp target/release/agent-galaxy target/release/agent-galaxy-mcp "$HOME/.cargo/bin/"`

## API 스모크

없음

## CI 게이트

- rust-tests: `cargo test --workspace --release`

## 차분 실행

없음 (기존 기록·장부 경로를 바꾸지 않음 — 보관함은 새 경로를 추가하고 기존 위치는 읽기만 한다)

## 브라우저 필요 항목

없음

## 판정과 환류

- 판정: 검사 실패·보호 산출물 변경·API 실패 중 하나라도 있으면 REJECT / 그 밖에 `unknown`이 남으면 UNKNOWN / 모두 통과면 ACCEPT.
- seed(변경 전)에서도 통과하는 검사는 `non_discriminating`으로 표시된다 — 결과물을 가려내지 못하는 검사라는 뜻이며, 그것만으로 거절하지는 않는다.
- 증인은 판정 줄(`ACCEPT`/`REJECT`/`UNKNOWN`)과 `witness-report.json` 경로, critical 지적 목록만 골 세션에 돌려준다.
- 증인 판정이 REJECT면 골 세션이 지적된 PLAN.md 작업을 `[!]`로 되돌리고 RECOVERY.md 실패 루프로 고친 뒤 증인 재검증을 다시 받는다. 증인 재검증은 최대 3회이고, 3회째도 REJECT면 PROGRESS.md에 `BLOCKED:`를 적고 멈춘다.
- UNKNOWN이면 남은 `unknowns`를 PROGRESS.md `리스크 / 블로커`에 옮겨 적는다. 원인이 환경(폰 잠김·속도 제한)이면 사람이 확인할 항목으로 넘긴다.

# agent-galaxy 에이전트 하네스 -- 프로젝트 스펙

## 기술 스택

- 기존 Rust 워크스페이스(`crates/agent-galaxy-{protocol,vision,core,mcp,cli}`), QuickJS 스크립트 엔진(rquickjs), tokio.
- 훅 스크립트: Python 3 표준 라이브러리만(맥 기본, 외부 패키지 금지).
- 플러그인 매니페스트: Claude Code(`.claude-plugin`), Codex(`.codex-plugin`, `.agents/plugins`).

## 프로젝트 구조 (추가분)

```
crates/agent-galaxy-cli/src/main.rs     setup·ready·script --file/--save
crates/agent-galaxy-core/src/setup.rs   하네스별 설치·점검 (신규)
crates/agent-galaxy-core/src/ready.rs   ReadyReport (신규)
crates/agent-galaxy-core/src/scripting.rs  android.ready, verified 경고, 보관함
plugin/agent-galaxy/                    공유 플러그인 폴더 (신규)
.claude-plugin/marketplace.json, .agents/plugins/marketplace.json
skill/agent-galaxy → plugin/agent-galaxy/skills/agent-galaxy 로 이동(사본 1개만)
workflows/*.js                          예제 (머리 주석 규약)
docs/eval-codemode-hook.md              비교 시험 결과
```

## 검증 명령

```bash
cargo test --workspace --release
cargo build --release
./target/release/agent-galaxy ready
./target/release/agent-galaxy --allow-control script --file workflows/youtube-search.js --args '{"query":"Claude Code"}'
./target/release/agent-galaxy setup all --no-phone
python3 plugin/agent-galaxy/hooks/codemode_nudge.py --selftest
claude plugin validate plugin/agent-galaxy   # 가능한 버전에서
codex mcp list
```

## 완료 정의

- 01_PRD의 모든 AC 체크, Phase 종료 조건 통과, 가정 원장 blocking 0.
- 실기기 확인이 필요한 AC는 실제 출력(JSON)을 근거로 남긴다. 기억·추정으로 체크하지 않는다.

## 절대 하지 마

- 페어링 코드·PIN을 로그·감사·출력에 남기기, 잠금·생체 인증을 대신 풀기.
- Antigravity·Codex 설정 파일을 백업 없이 덮어쓰기, 기존 MCP 항목 지우기.
- 훅이 도구 실행을 막게 만들기(권유만, fail-open).
- README·스킬에 비공개 협업 출처나 내부 경로(`/Users/…`, 볼트 이름) 넣기.
- 공개 저장소에 시크릿 커밋.

## 항상 해

- 스킬은 플러그인 폴더 한 곳만 정본, 다른 곳은 링크.
- 새 워크플로는 머리 주석 규약 + `verified` 결과.
- 변경 뒤 실기기 한 번 확인(폰 준비가 안 되면 "미확인"으로 기록).

## 배포 방법

1. `cargo test` → 커밋 → `git push origin HEAD:main` → `git push origin HEAD:rust`
2. `cargo install --path crates/agent-galaxy-cli --locked --force`
3. `agent-galaxy setup all`(이 맥), 기존 user 스킬·user MCP 중복 정리

## 환경변수

| 이름 | 용도 |
|---|---|
| AGENT_GALAXY_RUNTIME_DIR | 런타임 폴더(카운터·감사·관찰 캐시) |
| AGENT_GALAXY_WORKFLOWS_DIR | 보관함 경로 재지정 |
| AGENT_GALAXY_GROUNDING_URL | 다른 grounding 서버 |
| AGENT_GALAXY_NUDGE_THRESHOLD | 훅 권유 임계(기본 3) |

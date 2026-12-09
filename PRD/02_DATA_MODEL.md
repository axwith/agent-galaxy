# agent-galaxy 에이전트 하네스 -- 데이터 모델

DB는 없다. 하네스가 다루는 것은 파일과 JSON 결과다.

## 전체 구조

```
저장소 axwith/agent-galaxy
├── .claude-plugin/marketplace.json ──┐
├── .agents/plugins/marketplace.json ─┤ 같은 플러그인 폴더를 가리킴
└── plugin/agent-galaxy/  ◄───────────┘
    ├── .claude-plugin/plugin.json      (Claude)
    ├── .codex-plugin/plugin.json       (Codex)
    ├── .mcp.json                       (MCP: agent-galaxy-mcp --allow-control)
    ├── hooks/hooks.json                (Claude 훅 등록)
    ├── hooks/codex-hooks.json          (Codex 훅 등록)
    ├── hooks/codemode_nudge.py         (공유 훅 스크립트)
    └── skills/agent-galaxy/            (라우터 + references/*.md, apps.md 포함)

사용자 맥
├── ~/.config/agent-galaxy/workflows/*.js      워크플로 보관함 (Workflow)
├── $RUNTIME/codemode-counter.json             훅 카운터 (NudgeCounter)
└── ~/.gemini/antigravity{,-ide,-cli}/
    ├── mcp_config.json  ← setup antigravity가 병합
    └── skills/agent-galaxy → 플러그인 스킬
```

## 엔티티 상세

### Workflow (보관함의 .js 한 개)
| 필드 | 위치 | 설명 |
|---|---|---|
| name | 파일 이름 | `--name`으로 부름 |
| description | 머리 주석 `// @description` | `--list`에 표시 |
| args | 머리 주석 `// @args {query, limit}` | 받는 인자 |
| success | 머리 주석 `// @success …` | 성공 신호(사람이 읽는 문장) |
| source | 본문 | QuickJS, `android.*` SDK |

### WorkflowResult (스크립트 마지막 식의 값)
| 필드 | 타입 | 필수 | 설명 |
|---|---|---|---|
| ok | bool | O | 실행이 끝까지 갔나 |
| verified | bool | O | 성공 신호를 실제로 확인했나 |
| evidence | object | O(verified일 때) | 확인 근거(선택된 탭, 열린 패키지 등) |
| steps | array | 권장 | `{step, s}` 단계별 경과 초 |
| warnings | array | 러너가 추가 | `UNVERIFIED_RESULT` 등 |

### ReadyReport (`agent-galaxy ready` / `android.ready()`)
| 필드 | 타입 | 설명 |
|---|---|---|
| ready | bool | 조작해도 되는가 |
| blockers | `[{code, human_action}]` | LOCKED · SCREEN_OFF · NO_DEVICE · PAUSED · GROUNDING_DOWN(요청 시) |
| warnings | `[{code, note}]` | NOT_CHARGING · STAY_AWAKE_OFF · PORT_NOT_FIXED |
| device | object | serial, model, transport(usb/wifi), battery, charging |

### NudgeCounter (훅 상태, 세션별)
| 필드 | 설명 |
|---|---|
| session_id | 하네스가 주는 세션 ID |
| consecutive | `script` 없이 이어진 조작 호출 수 |
| nudged_at | 마지막 권유 시각(같은 연속 구간에 한 번만) |

> ⚠️ 가정 A-03: 조작 호출 판정 = MCP `act`/`tap`/`swipe`/`type`/`fill`/`key`/`scroll`/`launch` 도구 또는 Bash의 `agent-galaxy … (tap|swipe|type|fill|key|scroll|back|home|launch)` — 아니라면 알려주세요

## 관계

- Workflow 1 → 실행마다 WorkflowResult 1.
- 스크립트는 시작에 ReadyReport를 1회 얻는다(`android.ready()`).
- NudgeCounter는 세션당 1, `script` 호출에서 0으로.

## 왜 이 구조인가

- 플러그인 폴더 하나를 세 하네스가 공유해야 스킬·훅이 한 번 고치면 같이 바뀐다(이번 세션에 스킬 사본 3곳 동기화로 고생).
- 보관함을 `~/.config`로: 맥 기본 `Application Support`는 사람이 못 찾는다. 기존 위치는 읽기 호환.

> ⚠️ 가정 A-02: 보관함 경로 `~/.config/agent-galaxy/workflows` — 아니라면 알려주세요

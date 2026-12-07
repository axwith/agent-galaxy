# agent-galaxy 명령 체계 (v0.3 설계)

상태 표시: ✅ 지금 있음 · 🔁 고침/세분화 · ➕ 추가

원칙
- 읽기 명령은 언제나 허용, 바꾸는 명령은 `--allow-control` 뒤에만.
- 대상 지정은 네 가지로 통일: `@e4`/`0004`(마지막 관찰 번호) · `x,y` · `--sel 'text=확인'`(접근성 선택자) · `--find "설명"`(UI-Venus).
- 모든 조작 명령은 `--observe-after`로 결과 화면까지 한 번에 돌려준다.

## 1. 연결 `connect`

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `devices` | ✅ | 연결된 폰 목록 |
| `connect` | ✅ | 페어링된 폰을 mDNS로 다시 찾아 붙임 |
| `pair <ip:port> <code>` | ➕ | 무선 디버깅 첫 페어링 |
| `doctor` | ➕ | adb·모델·IME·화면 켜짐 유지까지 한 번에 점검 |
| `status` | ✅ | 잠금·화면·앞 앱·정책 상태 |

## 2. 보기 `look` (읽기 전용)

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `observe [--som] [--mode tree\|auto]` | 🔁 | 스크린샷 + 번호 목록. OCR 제거, 트리 + 아이콘 박스 |
| `screenshot` | ➕ | 사진만 (가장 빠름) |
| `tree` | ➕ | 접근성 트리 전체(번호 없이 원본 구조) |
| `find --sel 'text~=배터리'` | ➕ | 선택자로 요소 찾기(번호·좌표 반환) |
| `locate "설명"` | ✅ | UI-Venus로 위치 찾기 |
| `read-text [--region]` | ➕ | 화면 글자 읽기 — OCR 대신 트리 텍스트 우선, 없으면 Venus/상위 모델 |
| `apps [--all]` | ✅ | 설치 앱 목록 |
| `wait --sel/--find/--change [--timeout]` | ➕ | 조건이 맞을 때까지 대기 |
| `wait-stable` | ✅ | 화면 멈출 때까지 대기 |

## 3. 손 `do` (`--allow-control` 필요)

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `tap <대상>` | 🔁 | 번호·좌표·`--sel`·`--find` 네 방식 |
| `long-press <대상>` | 🔁 | 지금은 `tap --long` → 독립 명령 |
| `double-tap <대상>` | ➕ | |
| `swipe up\|down\|left\|right\|x1,y1,x2,y2` | ✅ | 키보드 열려 있으면 먼저 내림 |
| `scroll <방향> --until <대상>` | ➕ | 대상이 보일 때까지 스크롤 |
| `type "글자"` | ✅ | 한글·이모지 |
| `fill <대상> "글자"` | ➕ | 눌러서 비우고 입력 + 입력값 다시 읽어 확인 |
| `key back\|home\|enter\|recents …` | ✅ | |
| `launch <패키지\|URL\|액티비티>` | 🔁 | URL·딥링크 추가, 기존 화면 지우고 열기 `--fresh` |
| `stop <패키지>` | ✅ | |
| `rotate` | ➕ | |

## 4. 흐름 `flow`

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `batch steps.json` | ➕ | 여러 단계를 한 번에, 한 단계라도 실패하면 멈춤 |
| `run-case <파일>` | ➕ | 시험 케이스(검증 포함) 실행 — 지금 `scripts/cases_a53.py`를 명령으로 |

## 5. 안전·개입 `safety`

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `pause [이유]` / `resume` | ✅ | 사람이 넘겨받기 (`resume`은 MCP에 노출 안 함 ➕) |
| `wait-auth` | ✅ | 잠금·지문·PIN은 사람에게 |
| `policy` | ➕ | 차단 앱·위험 단어·현재 허용 상태 보기 |
| `stay-awake on\|off` | ➕ | 충전 중 화면 켜짐 유지 |
| `audit [--tail N]` | ➕ | 감사 로그 보기 |

## 6. 기록·진단 `debug`

| 명령 | 상태 | 하는 일 |
|---|---|---|
| `record --seconds N` | ➕ | 화면 녹화 |
| `logcat [--package]` | ➕ | 앱 로그 |
| `diagnose` | ➕ | 비밀값 가린 진단 묶음 |

## MCP 도구 (기본 10개로 압축)

`android_status` · `android_observe` · `android_locate` · `android_find` · `android_tap` · `android_type`/`fill` · `android_swipe`/`scroll` · `android_key` · `android_launch` · `android_wait`
고급 프로필에서만: `batch`, `record`, `logcat`, `stop`. `resume`은 MCP에 없음(사람만).

## 라우터

`~/.claude/skills/agent-galaxy/SKILL.md`가 요청을 위 6개 묶음으로 보낸다. 묶음별 절차는 `references/{connect,look,do,flow,safety,debug}.md`.

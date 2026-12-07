# agent-galaxy 인계 — 좌표 그라운딩 실측과 Rust판 agent-iphone 재분석 (2026-12-07)

github-analyzer 세션에서 잰 결과를 agent-galaxy 작업에 넘긴다. agent-galaxy는 이미 Rust 이식(93a7b94)과 UI-Venus 그라운딩(9df2b1e, OCR 제거 34e1d2b)이 들어가 있으므로, 이 문서는 "무엇을 더 붙이고 무엇을 붙이지 말지"만 다룬다. 측정 스크립트·원자료는 `~/github-analyzer/RESEARCH/iphone-vision-stack-bench_20261206/bench/`에 있다.

## 1. 실측 요약 (맥 스튜디오 M1 Ultra)

한국어 모바일 웹(국내 사이트 44화면, 132문항, 아이콘 41, 지시문은 GPT-6.2 astra가 기능 중심으로 작성) — 화면을 보고 좌표를 직접 찍는 방식:

| 모델 | 정확도 | 1회 응답 |
|---|---|---|
| Claude Opus 5.5 | 94.7% | 2.45초 |
| Claude Haiku 5.5 | 93.9% | 1.83초 |
| Claude Fable 5.2 | 92.4% | 1.36초 |
| UI-Venus-1.5-8B (MLX 4bit) | 91.7% | 2.06초 |
| UI-Venus-1.5-2B (MLX 6bit) | 84.8% (한국어 글자 81.3%) | 0.75초 |
| Holo2-4B (MLX 4bit) | 78.0% | 1.40초 |
| Grok 4.7 / 4.20 | 41~53% | — |

원래 구조(파서 목록에서 Opus가 고르기)는 Tesseract 75.8%, RapidOCR+OmniParser 83.3%, Apple Vision+OmniParser 89.4%. 실패 대부분은 파서가 정답을 목록에 못 담아서였다 — OCR 제거 결정은 실측으로 뒷받침된다.

## 2. 혼합 구성 실측 — 화면 변화 기반 폴백은 효과 없음

실제 사이트를 헤드리스 브라우저(iPhone 15 Pro, ko-KR)로 열고 2B로 실제 클릭, 1.5초 뒤 URL·새 탭·픽셀 차이로 "화면 변화"를 보고 변화가 없을 때만 Haiku로 넘겼다(116문항, 16문항은 사이트 변경으로 제외).

- 2B 단독 86.2%, Haiku 단독 86.2%, 혼합 86.2% — 개선 0.
- 2B 오답 16건 전부 화면이 바뀌어 감지 실패(웹에선 엉뚱한 곳을 눌러도 대개 이동함).
- 폴백 11건은 전부 2B가 맞았는데 화면이 안 바뀐 경우(입력창·펼침 메뉴).
- 2B와 Haiku는 서로 다른 문항을 틀린다: 둘 다 맞음 89 / 2B만 11 / Haiku만 11 / 둘 다 틀림 5. 누가 맞는지 가릴 수 있으면 이론상 95.7%.

**붙이지 말 것:** "탭 후 화면 변화 없음 → 상위 모델" 규칙을 정확도 보강 장치로 쓰지 않는다. 오답을 못 잡는다.
**붙여 볼 것:** (a) 위험 동작(전송·결제·삭제)과 실패 재시도는 처음부터 Haiku/Opus. (b) 2B와 Haiku를 병렬로 불러 좌표가 같은 요소를 가리키면 실행, 다르면 Opus로 판정 — 속도는 Haiku 수준이 되지만 정확도 상한이 높다(미실측).

### 2-1. 좌표 일치 검사도 이득 없음 (한국어 132문항 기존 결과로 계산)

2B와 Haiku를 동시에 부르고 좌표가 50px 안에서 일치하면 2B 좌표로 실행, 다르면 Opus 좌표로 실행: 94.7%·평균 2.51초(Opus 호출 26/132). Opus 단독 94.7%·2.45초와 같고, Haiku 단독 93.9%·1.83초보다 1문항 더 맞히는 대신 0.7초 느리다.

**권고(오너 판단 반영):** 기본 그라운딩 모델을 UI-Venus 2B에서 **Claude Haiku 5.5 좌표 직접**(0~1000 정규화 좌표)으로 바꾼다. 위험 동작·실패 재시도만 Opus 5.5. 로컬 UI-Venus는 화면을 외부로 보내면 안 되는 앱에만(이때는 2B 대신 8B, 한국어 91.7%).

## 3. Rust판 agent-iphone(f65e0150, v0.2.0)에서 확인한 것

분석 문서: `~/github-analyzer/30-analysis/minpeter__agent-iphone-experiments__rust/` (`_map-diff.md`, `_explain-observe-diff.md`, `_pitfalls-recheck.md`, `_trace-act-grounding.md`).

- 그라운딩 결합 지점: `crates/agent-iphone-core/src/service.rs:2923` `resolve_optional_target_with_meta` — x/y + `coord_space`(pixel/point/normalized/hid)를 `to_hid_point`로 변환. 모델 좌표(0~1000)는 `normalized`로 넘기면 된다.
- 탭 후 변화 판정 헬퍼는 없다. 가까운 것은 `wait`의 `screen_changed`(`service.rs:2233`), `compute_visual_diff`(`vision/src/diff.rs:112`) — 단, 위 2절 결과처럼 정확도 판정에는 쓰지 말 것.
- 맥 Auto 모드는 Apple Vision 글자만 내고 OmniParser 아이콘을 합치지 않는다(`vision/src/lib.rs:99-124`). 한국어에서 Apple Vision 단독 정답 포함률 73.5%.
- 남은 함정: 같은 `request_id` 재전송이 정책 검사보다 캐시를 먼저 봐 일시정지 우회(`core/src/service.rs:1556-1560`), 감사 로그 경로 미설정으로 감사 기록 없음(`core/src/policy.rs:257`).
- 고쳐진 것: `phone_push` 읽기 전용 가드(`mcp/src/server.rs:402`), 데몬 경유 가드 우회.

## 4. 측정 한계

- 한국어 웹 화면이다. 네이티브 앱(카카오톡 등)은 미측정 — 갤럭시 실기로 기본 앱 화면을 재면 메워진다(오너 허락 필요).
- 지시문에 위치 힌트("상단 오른쪽")가 섞여 실제보다 쉬웠을 수 있다.
- 1회 탭 단위 측정이다. 여러 단계 작업의 누적 오류는 재지 않았다.
- 라우터 키 `insane-router-key-github-analyzer`(하루 2만 회, 12-07 상향)로 잰 값이다. agent-galaxy는 자기 키를 쓴다.

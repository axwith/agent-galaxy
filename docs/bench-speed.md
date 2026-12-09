# 속도 측정 (갤럭시 A53 5G · Android 16 / One UI 8 · 무선 ADB 고정 포트)

모든 수치는 실제 폰에서 잰 값이다. 원자료는 `docs/bench-speed/*.json`.

## observe: 화면 캡처와 화면 구조 읽기 동시 실행 (2026-12-09)

`python3 scripts/bench_observe.py <이전 실행 파일> <이후 실행 파일> --n 7` — 데몬 경유, `observe --elements ax`, 잠금 화면(화면 켜짐), 실행 파일마다 데몬을 새로 띄우고 첫 1회는 예열로 버림.

| 실행 파일 | 중앙값 | 7회 (초) |
|---|---|---|
| 이전 (d9c9348, 캡처 뒤 트리) | 1.389초 | `docs/bench-speed/observe.json` old |
| 이후 (캡처·트리 동시) | 0.747초 | `docs/bench-speed/observe.json` new |

목표(0.99초 미만) 충족. CLI 프로세스 시작·종료 시간이 포함된 벽시계 값이다.

## 실행 방식 4종

(아래 절은 M2-T6에서 채운다.)

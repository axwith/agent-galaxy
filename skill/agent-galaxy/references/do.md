# do — 손 (`--allow-control`)

| 하려는 것 | 명령 |
|---|---|
| 앱 열기 | `launch <패키지>` (설정 루트로: `adb shell am start -W --activity-clear-task -a android.settings.SETTINGS`) |
| 누르기 | `tap 0007` · `tap 540,1200` · `tap --find "파란 확인 버튼"` · 길게 `tap 0007 --long` |
| 입력 | `type "안녕" --into 0012` (입력창을 먼저 눌러 포커스) |
| 스크롤 | `swipe up`(내용이 위로 = 아래 항목 보기) / `swipe down` |
| 키 | `key back` · `key home` · `key enter` · `key recents` |
| 닫기 | `stop <패키지>` |

- 누른 뒤 결과 확인: `tap ... --observe-after --som`.
- 처음 여는 앱은 팝업(업데이트 알림·권한·약관)이 먼저 뜰 수 있다. "나중에"·"닫기"는 눌러도 되지만 권한 허용·약관 동의는 오너에게 묻는다.
- One UI 설정은 강제 종료해도 마지막 하위 화면이 복원된다 → 위 루트 명령 사용.

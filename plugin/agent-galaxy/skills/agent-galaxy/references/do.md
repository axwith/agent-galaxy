# do — 손 (`--allow-control`)

| 하려는 것 | 명령 |
|---|---|
| 앱 열기 | `launch <패키지>` · URL/딥링크 `launch --uri https://…` · 새로 열기 `--kill-existing` |
| 누르기 | `tap @e7` · `tap 'text="확인"'` · `tap 540 1200` · `tap --find "파란 확인 버튼"` · 길게 `--long` · 두 번 `--double` |
| 입력 | 입력창을 먼저 눌러 포커스 → `type "안녕"` (한글·이모지 OK, APK 불필요). 한 번에: `fill @e12 "안녕"` |
| 스크롤 | `scroll down` · 대상이 보일 때까지 `scroll down --until 'label~="휴대전화 정보"'` |
| 키 | `back` · `home` · `key enter` · `key ctrl+a` |
| 닫기 | `terminate <패키지>` |

- 탭은 바뀐 화면을 결과의 `screen`으로 돌려준다(최대 2.5초 변화 대기, `--no-wait`로 끔). 관찰 이미지까지: `--observe-after` (+ `--som`).
- 글자 입력 결과의 `value_changed:false`·`warning`이면 Enter(`--submit`)는 보내지 않는다(자동 보류).
- `NO_FOCUSED_FIELD`: 입력창이 포커스되지 않았다 → 입력창을 tap한 뒤 다시.
- 처음 여는 앱은 팝업(업데이트 알림·권한·약관)이 먼저 뜰 수 있다. "나중에"·"닫기"는 눌러도 되지만 권한 허용·약관 동의는 사람에게 묻는다.
- One UI 설정은 강제 종료해도 마지막 하위 화면이 복원된다 → `launch --uri` 대신 `adb shell am start -W --activity-clear-task -a android.settings.SETTINGS`.

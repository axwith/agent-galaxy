# apps — 앱별 요령 (실측)

각 항목은 실제 폰에서 확인한 경로다. 실측 기기: 갤럭시 A53 5G · Android 16 / One UI 8 · 무선 ADB. 다른 기기·앱 버전에서는 문구·패키지가 다를 수 있으니 먼저 `read`로 확인한다.

## 유튜브 (com.google.android.youtube)

- 실측: 2026-12-08, 갤럭시 A53
- 검색은 딥링크가 가장 빠르다: `android.openUri("https://www.youtube.com/results?search_query=<질의>&sp=<필터>")` — 이번 주 `EgIIAw%253D%253D`, 오늘 `EgIIAg%253D%253D`, 이번 달 `EgIIBA%253D%253D`. 결과까지 약 3.8초.
- 영상 제목·조회수는 접근성 트리에 없다(이미지로 그려짐). 고르기는 `tapFind("광고가 아닌 첫 번째 영상의 썸네일 이미지")` 또는 스크린샷을 보고 판단.
- 자동 재생 때문에 `uiautomator dump`는 "could not get idle state"로 실패한다. 기본 보조 프로그램 경로(read)를 쓴다.
- 쇼츠는 재생 중에도 구독·좋아요 라벨이 트리에 안 나올 수 있다.
- 성공 신호: 탭 뒤 액티비티가 바뀌었거나 구독·좋아요·공유 라벨이 보임 (`workflows/youtube-search.js`).

## X(트위터) — 폰 크롬

- 실측: 2026-12-08, 갤럭시 A53 · 크롬 158
- X 앱이 없으면 크롬 `https://x.com/search?q=<질의>&src=typed_query&f=live`. 로그인 필요(사람이 크롬에서 직접).
- 로그인 리다이렉트 뒤 `f=live`가 빠져 **'인기' 탭이 열린다**. 결과를 쓰기 전에 선택된 탭을 확인하고 '최신'을 누른다.
- 크롬이 웹 내용을 접근성 트리에 안 내보낼 때가 있다("웹 보기" 하나만 보임). 그때는 크롬 개발자 도구 연결로 DOM을 직접 읽는다: `adb forward tcp:9333 localabstract:chrome_devtools_remote` → `http://127.0.0.1:9333/json`의 탭에 `Runtime.evaluate` (`workflows/x_to_docs.py`). 화면에서는 실제로 검색·스크롤이 보인다.
- 성공 신호: 선택된 탭이 '최신'이고 글이 1개 이상 (`evidence.selected_tab`).

## 크롬 (com.android.chrome)

- 실측: 2026-12-08, 갤럭시 A53 · 크롬 158
- 링크 열기는 `android.openUri(url)`. 주소창 입력보다 빠르고 오타가 없다.
- 웹 내용 트리가 비면(위 X 항목) 개발자 도구 연결을 쓴다. 이 연결은 USB·무선 디버깅이 켜져 있으면 별도 설정 없이 열린다.
- 성공 신호: `read`의 주소창(`role=input`) 라벨이 기대 URL을 포함.

## 구글 문서

- 실측: 2026-12-08, 갤럭시 A53
- 폰에서 문서를 타이핑하지 말고 맥에서 만든다(`gws docs documents create` → `gws docs +write`), 그다음 폰에서 `openUri(https://docs.google.com/document/d/<id>/edit)`로 연다.
- 크롬으로 열면 "문서 앱으로 편집" 팝업이 뜬다 — '아니요'는 눌러도 되고 앱 설치는 사람에게 묻는다.
- 드라이브 용량이 가득 차면 `storageQuotaExceeded`로 실패한다(사람이 정리).
- 성공 신호: `gws docs documents get` 본문에 넣은 첫 글 링크가 있음.

## 삼성 시계 (com.sec.android.app.clockpackage)

- 실측: 2026-12-07, 갤럭시 A53
- 스톱워치의 "시작" 버튼이 보조 프로그램 트리에 빠진다. `tapFind("스톱워치 시작 버튼")` 또는 선택자 대신 말로 찾기를 쓴다.
- 성공 신호: 시간 표시가 0이 아닌 값으로 바뀜(`read` 두 번 비교).

## 설정 (com.android.settings)

- 실측: 2026-12-07, 갤럭시 A53
- One UI 설정은 강제 종료해도 마지막 하위 화면이 복원된다 → `adb shell am start -W --activity-clear-task -a android.settings.SETTINGS`.
- 설정 검색 화면은 다른 패키지(`com.android.settings.intelligence`)다.
- 화면 바로 가기 인텐트가 가장 빠르다(예: `android.settings.DISPLAY_SETTINGS`). 스크립트에서는 `android.openSettings("DEVICE_INFO_SETTINGS")`(2026-12-14 A53: 휴대전화 정보가 바로 열림, `workflows/settings-android-version.js`).
- 성공 신호: `read`의 `foreground_package`와 화면 제목 라벨.

## Google Flow (이미지·영상 생성) — 폰 크롬

- 실측: 2026-12-09, 갤럭시 A53 · 크롬, 로그인된 Google 계정(사람이 미리 로그인)
- 주소 `https://labs.google/fx/tools/flow` → `flow.google.com`으로 넘어간다. 쿠키 창은 동의하지 말고 '나중에', 새 모델 소개 창은 '시작하기'로 닫는다. '새 프로젝트'를 누르면 `flow.google.com/project/<id>`가 열린다.
- 입력창은 `contenteditable`(자리표시 "무엇을 만들고 싶으신가요?"). 글자는 개발자 도구 연결로 `document.execCommand('insertText')`로 넣어도 되지만, **생성 버튼(→)은 페이지 안 click()으로는 안 눌린다 — 폰에서 실제로 탭**한다. 버튼 위치는 `getBoundingClientRect()` × `devicePixelRatio`(A53 2.8125) + 상태바·주소창 높이(A53 244px).
- 모델 칩(예 "Nano Banana 3 · 16:9 · x2")을 누르면 이미지/동영상 전환·비율·개수가 나온다. 이미지 생성 0크레딧(Nano Banana 3, x2, 29초). 동영상(Omni 1.2 Flash, 720p, 8초)은 x1 24크레딧·x2 48크레딧 — **크레딧을 쓰는 작업이니 개수는 x1로 시험**한다. 설정 메뉴는 칩을 한 번 더 눌러 닫는다(Escape로는 안 닫힘).
- 이미지→영상: 동영상 모드에서 '프레임'을 고르면 입력창에 '시작'·'종료' 칸이 생긴다. '시작'을 누르면 프로젝트 이미지 목록이 열리고 제목으로 고른다.
- 폰 '뒤로' 키로 키보드를 닫으려 하면 Flow 첫 화면으로 빠진다. 키보드는 그대로 두거나 프로젝트 주소를 다시 연다.
- 성공 신호: 이미지 = 새 `<img>`(가로 256px 이상) 2장. 영상 = 목록에 `play_circle` 아이콘 카드가 새로 생김(목록에는 `<video>`가 없다). 카드를 열고 재생하면 `<video>`가 `duration≈8`, `currentTime`이 늘어난다. 진행률 `NN%`는 생성 중에만 보인다.
- 이 작업은 크롬 웹 DOM을 읽어야 해서 JS SDK만으로는 못 짠다 — 파이썬 + 개발자 도구 연결(`workflows/x_to_docs.py`와 같은 방식).

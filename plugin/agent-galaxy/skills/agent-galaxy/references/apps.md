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
- 화면 바로 가기 인텐트가 가장 빠르다(예: `android.settings.DISPLAY_SETTINGS`).
- 성공 신호: `read`의 `foreground_package`와 화면 제목 라벨.

# debug — 느림·실패

- 관찰이 느림: observe의 `timings` 확인. 트리 약 3초가 정상 병목(uiautomator). 아이콘 첫 실행은 모델 로드로 느림.
- 한글 입력 실패 `result=0`: IME가 아직 안 붙음(재시도됨) · `result=3`: 입력창 포커스 없음 → 입력창을 먼저 tap.
- 스와이프 뒤 이상한 글자가 입력됨: 키보드가 열린 상태였던 것 — 최신 버전은 스와이프 전 키보드를 내린다.
- 같은 폰 두 개로 보임: 정상(IP + mDNS). 다른 기기와 섞이면 `-s <serial>`.
- 원작자 Rust판 비교용: `/tmp/aa-minpeter/bin/agent-android` (doctor·read·find·record·logcat 있음).

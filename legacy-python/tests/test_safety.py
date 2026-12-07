"""Safety gates that need a device: driven through AndroidSession with an in-memory fake phone."""

from __future__ import annotations

import json
import stat

import pytest

from agent_galaxy.adb import LAUNCH_FLAGS_CLEAR_TASK, AdbDevice
from agent_galaxy.policy import ControlPolicy, ControlPolicyError, match_risky_keyword
from agent_galaxy.service import AndroidSession


class FakeDevice:
    serial = "fake-serial"

    def __init__(self) -> None:
        self.fg = "com.android.settings"
        self.locked = False
        self.calling = False
        self.calls: list[tuple] = []

    def foreground_package(self):
        return self.fg

    def keyguard_showing(self):
        return self.locked

    def in_call(self):
        return self.calling

    def screen_size(self):
        return 1080, 2340

    def keyboard_shown(self):
        return False

    def tap(self, x, y):
        self.calls.append(("tap", x, y))

    def long_press(self, x, y):
        self.calls.append(("long_press", x, y))

    def swipe(self, *a):
        self.calls.append(("swipe", *a))

    def key(self, name):
        self.calls.append(("key", name))

    def type_text(self, text):
        self.calls.append(("type", text))
        return "input_text"

    def clear_text(self):
        self.calls.append(("clear",))
        return "keys"

    def launch(self, package, *, clear_task=False):
        self.calls.append(("launch", package, clear_task))

    def force_stop(self, package):
        self.calls.append(("stop", package))


@pytest.fixture
def session(tmp_path, monkeypatch):
    monkeypatch.delenv("AGENT_GALAXY_STRICT_BLOCK", raising=False)
    s = AndroidSession(allow_control=True, state_dir=tmp_path)
    s.policy.min_action_interval_ms = 0
    s._dev = FakeDevice()  # type: ignore[assignment]
    return s


def _observe(s: AndroidSession, *, fg="com.android.settings", obs_id="obs-1", labels=("검색", "연결")) -> None:
    els = [{"ref": f"@e{i}", "label": lab, "center": {"x": 100, "y": 100 * i}} for i, lab in enumerate(labels, 1)]
    s._obs_file.write_text(json.dumps({"observation_id": obs_id, "foreground_package": fg, "elements": els}))


# --- in call -----------------------------------------------------------
def test_in_call_blocks_control_but_not_reads(session):
    session.dev.calling = True
    _observe(session)
    with pytest.raises(ControlPolicyError) as e:
        session.tap("@e1")
    assert e.value.code == "IN_CALL"
    with pytest.raises(ControlPolicyError) as e:
        session.press_key("back")
    assert e.value.code == "IN_CALL"
    assert session.policy.check_action("observe", in_call=True) == "read_only_allowed"
    assert session.dev.calls == []


def test_status_reports_call_and_guards(tmp_path):
    s = AndroidSession(state_dir=tmp_path)

    class StatusDev(FakeDevice):
        def sdk_int(self):
            return 36

        def screen_on(self):
            return True

    s._dev = StatusDev()  # type: ignore[assignment]
    s.dev.calling = True
    st = s.status()
    assert st["in_call"] is True and st["locked"] is False
    assert st["guards"]["read_only"] is True and st["guards"]["blocks_in_call"] is True


# --- stale observation -----------------------------------------------------
def test_stale_observation_id_refused(session):
    _observe(session, obs_id="obs-2")
    with pytest.raises(ControlPolicyError) as e:
        session.tap("@e1", observation_id="obs-1")
    assert e.value.code == "STALE_OBSERVATION"
    # force only covers an app change, not a wrong observation id
    with pytest.raises(ControlPolicyError):
        session.tap("@e1", observation_id="obs-1", force=True)
    assert session.tap("@e1", observation_id="obs-2")["ok"]


def test_foreground_change_refused_unless_forced(session):
    _observe(session, fg="com.android.settings")
    session.dev.fg = "com.nordvpn.android"  # some other app jumped in front
    with pytest.raises(ControlPolicyError) as e:
        session.tap("@e2")
    assert e.value.code == "STALE_OBSERVATION"
    with pytest.raises(ControlPolicyError) as e:
        session.type_text("hi", target="@e1")
    assert e.value.code == "STALE_OBSERVATION"
    assert session.dev.calls == []
    assert session.tap("@e2", force=True)["ok"]
    assert session.dev.calls == [("tap", 100, 200)]


def test_pixel_tap_without_observation_id_skips_freshness(session):
    _observe(session, fg="com.android.settings")
    session.dev.fg = "com.sec.android.app.launcher"
    assert session.tap("540,1200")["ok"]


# --- risky labels and false positives ---------------------------------------
@pytest.mark.parametrize("label", [
    "전송", "보내기", "메시지 보내기", "전화 걸기", "게시하기", "카드 등록", "공유", "허용", "항상 허용",
    "음성 검색", "음성 입력", "마이크", "일정 참여하기", "신청하기", "삭제", "결제하기",
    "Send", "Call", "Publish", "Share", "Allow", "Voice search", "Microphone", "Delete", "Buy now",
])
def test_risky_labels_need_approval(label):
    assert match_risky_keyword(label), label


@pytest.mark.parametrize("label", [
    "검색창 지우기", "입력 지우기", "허용 안 함", "허용 안함", "거부", "취소", "게시판", "게시글",
    "자유 게시판", "등록된 기기", "Don't allow", "Deny", "Cancel", "Calendar", "Shared albums", "Calls",
    "Wi-Fi", "연결", "디스플레이", "소프트웨어 정보", "",
])
def test_safe_labels_pass(label):
    assert match_risky_keyword(label) is None, label


def test_risky_tap_refused_without_confirm(session):
    _observe(session, labels=("검색", "보내기"))
    with pytest.raises(ControlPolicyError) as e:
        session.tap("@e2")
    assert e.value.code == "APPROVAL_REQUIRED"
    assert session.tap("@e2", confirm_risky=True)["ok"]


# --- messenger enter ----------------------------------------------------------
@pytest.mark.parametrize("pkg", ["com.kakao.talk", "com.towneers.www", "org.telegram.messenger", "com.whatsapp",
                                 "com.samsung.android.messaging", "com.google.android.apps.messaging",
                                 "jp.naver.line.android", "com.discord"])
def test_enter_in_messenger_needs_approval(session, pkg):
    session.dev.fg = pkg
    for key in ("enter", "return", "ENTER"):
        with pytest.raises(ControlPolicyError) as e:
            session.press_key(key)
        assert e.value.code == "APPROVAL_REQUIRED"
    assert session.press_key("back")["ok"]
    assert session.press_key("enter", confirm_risky=True)["ok"]


def test_enter_outside_messenger_allowed(session):
    session.dev.fg = "com.android.chrome"
    assert session.press_key("enter")["ok"]
    assert not ControlPolicy().is_messenger("com.kakao.talkx")


# --- request id --------------------------------------------------------------
def test_request_id_runs_once(session, tmp_path):
    first = session.press_key("home", request_id="req-1")
    second = session.press_key("home", request_id="req-1")
    assert first["ok"] and "skipped" not in first
    assert second == {"ok": True, "skipped": True, "request_id": "req-1", "action": "press_key",
                      "done_at": second["done_at"]}
    assert session.dev.calls == [("key", "home")]
    mode = stat.S_IMODE((tmp_path / "requests.json").stat().st_mode)
    assert mode == 0o600


def test_failed_request_is_not_remembered(session):
    session.dev.calling = True
    with pytest.raises(ControlPolicyError):
        session.press_key("home", request_id="req-2")
    session.dev.calling = False
    assert "skipped" not in session.press_key("home", request_id="req-2")


def test_dry_run_does_not_remember(tmp_path):
    s = AndroidSession(allow_control=True, dry_run=True, state_dir=tmp_path)
    s._dev = FakeDevice()  # type: ignore[assignment]
    s.press_key("home", request_id="req-3")
    assert not (tmp_path / "requests.json").exists()


# --- launch / clear -------------------------------------------------------------
def test_launch_clear_task_passes_through(session):
    assert session.launch("com.android.settings", clear_task=True)["clear_task"] is True
    assert session.dev.calls == [("launch", "com.android.settings", True)]


def test_launch_blocked_in_call_and_for_auth_apps(session):
    with pytest.raises(ControlPolicyError) as e:
        session.launch("com.sktelecom.tauth")
    assert e.value.code == "BLOCKED_SENSITIVE_APP"
    session.dev.calling = True
    with pytest.raises(ControlPolicyError) as e:
        session.launch("com.android.settings")
    assert e.value.code == "IN_CALL"


def test_adb_launch_clear_task_force_stops_then_starts_with_flags():
    shells: list[str] = []

    class Dev(AdbDevice):
        def __init__(self):
            self.serial = "x"

        def shell(self, cmd, *, timeout=20.0):
            shells.append(cmd)
            if "resolve-activity" in cmd:
                return "priority=0\ncom.android.settings/.Settings\n"
            return "Starting: Intent"

    Dev().launch("com.android.settings", clear_task=True)
    assert shells[1] == "am force-stop com.android.settings"
    assert shells[2] == f"am start -f {LAUNCH_FLAGS_CLEAR_TASK:#x} -n com.android.settings/.Settings"
    assert LAUNCH_FLAGS_CLEAR_TASK == 0x10008000


def test_clear_text_taps_target_then_clears(session):
    _observe(session)
    res = session.clear_text(target="@e1")
    assert res["method"] == "keys"
    assert session.dev.calls == [("tap", 100, 100), ("clear",)]


@pytest.mark.parametrize("pkg", ["com.sktelecom.tauth", "com.kt.ktauth", "com.lguplus.smartotp",
                                 "com.kiwoom.heromts", "com.shcard.smartpay"])
def test_korean_auth_and_finance_apps_blocked(pkg):
    p = ControlPolicy(allow_control=True)
    with pytest.raises(ControlPolicyError) as e:
        p.check_action("tap", foreground_package=pkg)
    assert e.value.code == "BLOCKED_SENSITIVE_APP"


def test_nested_mic_button_does_not_make_search_bar_risky(session):
    """Settings search bar: container label "검색 음성 검색", mic button nested on its right."""
    bar = {"ref": "@e1", "label": "검색 음성 검색", "center": {"x": 540, "y": 2197},
           "bounds": {"x": 42, "y": 2140, "width": 996, "height": 114}}
    mic = {"ref": "@e2", "label": "음성 검색", "center": {"x": 793, "y": 2197},
           "bounds": {"x": 736, "y": 2140, "width": 114, "height": 114}}
    session._obs_file.write_text(json.dumps({"observation_id": "obs-1", "foreground_package": "com.android.settings",
                                             "elements": [bar, mic]}))
    assert session.tap("@e1")["ok"]
    with pytest.raises(ControlPolicyError) as e:
        session.tap("@e2")
    assert e.value.code == "APPROVAL_REQUIRED"
    assert session.dev.calls == [("tap", 540, 2197)]


# --- tap --find (UI-Venus grounding) goes through the same gates ---------------------
def _fake_locate(session, x, y, *, ref=None, switch_to=None):
    def locate(instruction):
        if switch_to:
            session.dev.fg = switch_to  # another app came to the front while the model was thinking
        el = {"ref": ref, "label": "?", "role": "button"} if ref else None
        return {"ok": True, "instruction": instruction, "x": x, "y": y, "ms": 900, "element": el,
                "screenshot_path": "/tmp/locate-1.png"}
    session.locate = locate  # type: ignore[method-assign]


def _search_bar_observation(session):
    bar = {"ref": "@e1", "label": "검색 음성 검색", "role": "button", "center": {"x": 540, "y": 2197},
           "bounds": {"x": 42, "y": 2140, "width": 996, "height": 114}}
    mic = {"ref": "@e2", "label": "음성 검색", "role": "button", "center": {"x": 793, "y": 2197},
           "bounds": {"x": 736, "y": 2140, "width": 114, "height": 114}}
    session._obs_file.write_text(json.dumps({"observation_id": "obs-1", "foreground_package": "com.android.settings",
                                             "elements": [bar, mic]}))


def test_tap_find_uses_label_at_the_grounded_point(session):
    _search_bar_observation(session)
    _fake_locate(session, 400, 2197, ref="@e1")
    assert session.tap_find("검색창")["ok"]
    _fake_locate(session, 793, 2197, ref="@e2")
    with pytest.raises(ControlPolicyError) as e:
        session.tap_find("오른쪽 아이콘")
    assert e.value.code == "APPROVAL_REQUIRED"
    assert session.dev.calls == [("tap", 400, 2197)]


def test_tap_find_instruction_risk_and_in_call(session):
    _fake_locate(session, 10, 10)
    with pytest.raises(ControlPolicyError) as e:
        session.tap_find("보내기 버튼")
    assert e.value.code == "APPROVAL_REQUIRED"
    session.dev.calling = True
    with pytest.raises(ControlPolicyError) as e:
        session.tap_find("확인 버튼")
    assert e.value.code == "IN_CALL"
    assert session.dev.calls == []


def test_tap_find_refuses_when_app_changed_during_grounding(session):
    _fake_locate(session, 10, 10, switch_to="com.nordvpn.android")
    with pytest.raises(ControlPolicyError) as e:
        session.tap_find("확인 버튼")
    assert e.value.code == "STALE_OBSERVATION"
    session.dev.fg = "com.android.settings"
    assert session.tap_find("확인 버튼", force=True)["ok"]


def test_tap_find_request_id_runs_once(session):
    _fake_locate(session, 10, 10)
    session.tap_find("확인 버튼", request_id="find-1")
    assert session.tap_find("확인 버튼", request_id="find-1")["skipped"] is True
    assert session.dev.calls == [("tap", 10, 10)]

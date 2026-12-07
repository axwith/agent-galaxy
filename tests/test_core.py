from pathlib import Path

import pytest

from agent_galaxy.cli import build_parser
from agent_galaxy.elements import Bounds, UiElement, normalize_ref
from agent_galaxy.fuse import fuse, tree_coverage_gap
from agent_galaxy.policy import ControlPolicy, ControlPolicyError
from agent_galaxy.tree import parse_tree

FIX = Path(__file__).parent / "fixtures"


def test_launcher_tree_drops_fullscreen_container_and_keeps_icons():
    els = parse_tree((FIX / "launcher.xml").read_text(), screen_w=1080, screen_h=2400)
    labels = [e.label for e in els]
    assert "Chrome" in labels and "YouTube" in labels
    assert "Home" not in labels  # full-screen non-interactive root is noise
    chrome = next(e for e in els if e.label == "Chrome")
    assert chrome.role == "button" and chrome.source == "tree"


def test_chrome_tree_misses_canvas_buttons():
    els = parse_tree((FIX / "chrome_canvas.xml").read_text(), screen_w=1080, screen_h=2400)
    assert not any(e.label in ("확인", "취소", "결제하기") for e in els)
    assert any(e.identifier and e.identifier.endswith("url_bar") for e in els)


def _el(label, x, y, w, h, src="rapidocr"):
    return UiElement("@e0", label, Bounds(x, y, w, h), "button", source=src)


def test_fuse_adds_vision_only_targets_and_dedupes_covered():
    tree = [_el("Settings", 0, 0, 200, 100, "tree"), _el("ICON", 300, 0, 100, 100, "tree")]
    vision = [
        _el("Settings", 10, 10, 150, 60),  # covered by tree
        _el("저장", 310, 20, 60, 40),  # labels the unlabeled tree node
        _el("확인", 100, 600, 300, 140),  # canvas-only target
    ]
    out = fuse(tree, vision, image_height=2400)
    labels = [e.label for e in out]
    assert labels.count("Settings") == 1
    assert "저장" in labels and "확인" in labels
    assert [e.ref for e in out] == ["@e1", "@e2", "@e3"]
    gap = tree_coverage_gap(tree, vision)
    assert gap["vision_only"] == 1


def test_big_container_does_not_swallow_vision_targets():
    tree = [_el("WebView", 0, 200, 1080, 2000, "tree")]
    vision = [_el("확인", 100, 600, 300, 140)]
    assert len(fuse(tree, vision, image_height=2400)) == 2


@pytest.mark.parametrize("raw", ["@e4", "e4", "4", "0004"])
def test_normalize_ref(raw):
    assert normalize_ref(raw) == "@e4"


def test_policy_gate_order(tmp_path):
    p = ControlPolicy.from_flags(state_dir=tmp_path)
    assert p.check_action("observe") == "read_only_allowed"
    with pytest.raises(ControlPolicyError) as e:
        p.check_action("tap")
    assert e.value.code == "CONTROL_DISABLED"

    p = ControlPolicy.from_flags(allow_control=True, state_dir=tmp_path)
    p.set_paused(True, "test")
    with pytest.raises(ControlPolicyError) as e:
        p.check_action("tap")
    assert e.value.code == "PAUSED_BY_HUMAN"
    p.set_paused(False)

    with pytest.raises(ControlPolicyError) as e:
        p.check_action("tap", keyguard_showing=True)
    assert e.value.code == "AUTH_REQUIRED"

    with pytest.raises(ControlPolicyError) as e:
        p.check_action("tap", foreground_package="viva.republica.toss")
    assert e.value.code == "BLOCKED_SENSITIVE_APP"
    p.min_action_interval_ms = 0
    assert p.check_action("tap", foreground_package="viva.republica.toss", confirm_risky=True)

    with pytest.raises(ControlPolicyError) as e:
        p.check_target_label_risk("결제하기")
    assert e.value.code == "APPROVAL_REQUIRED"
    with pytest.raises(ControlPolicyError):
        p.check_action("press_key", {"key": "power"})
    audit = (tmp_path / "audit.jsonl").read_text()
    assert "CONTROL_DISABLED" in audit


def test_audit_redacts_text(tmp_path):
    p = ControlPolicy.from_flags(allow_control=True, state_dir=tmp_path)
    p.check_action("type_text", {"text": "secret-pin-1234"})
    assert "secret-pin" not in (tmp_path / "audit.jsonl").read_text()


def test_strict_block_cannot_be_overridden(tmp_path, monkeypatch):
    monkeypatch.setenv("AGENT_GALAXY_STRICT_BLOCK", "1")
    p = ControlPolicy.from_flags(allow_control=True, state_dir=tmp_path)
    with pytest.raises(ControlPolicyError):
        p.check_action("tap", foreground_package="com.kakaobank.channel", confirm_risky=True)


@pytest.mark.parametrize("raw,expected", [
    ("[512,300]", (512.0, 300.0)),
    ("<think>x</think> [100, 200]", (100.0, 200.0)),
    ("[100,200,300,400]", (200.0, 300.0)),
    ("no point", None),
])
def test_grounding_parse_point(raw, expected):
    from agent_galaxy.grounding import parse_point

    assert parse_point(raw) == expected


def test_locate_is_read_only(tmp_path):
    p = ControlPolicy.from_flags(state_dir=tmp_path)
    assert p.check_action("locate") == "read_only_allowed"


def test_cli_tap_find_parses():
    args = build_parser().parse_args(["tap", "--find", "검색 버튼"])
    assert args.find == "검색 버튼" and args.target is None


def test_cli_json_flag_after_subcommand():
    args = build_parser().parse_args(["status", "--json"])
    assert args.json is True


ONEUI_85_LOCKED = """    KeyguardServiceDelegate
      showing=true
      KeyguardStateMonitor
        mIsShowing=true
"""


def test_keyguard_reads_policy_state_monitor():
    from agent_galaxy.adb import parse_keyguard_showing

    assert parse_keyguard_showing(ONEUI_85_LOCKED)  # window flags missing, policy monitor says locked
    assert parse_keyguard_showing("    isKeyguardShowing=true\n")
    assert not parse_keyguard_showing("        mIsShowing=false\n    isKeyguardShowing=false\n")
    assert not parse_keyguard_showing("")


def test_in_call_any_sim():
    from agent_galaxy.adb import parse_in_call

    assert not parse_in_call("    mCallState=0\n    mCallState=0\n")
    assert parse_in_call("    mCallState=0\n    mCallState=2\n")  # second SIM off-hook
    assert parse_in_call("    mCallState=1\n")  # ringing
    assert not parse_in_call("")  # no telephony (tablet / emulator)


def test_cli_new_flags_parse():
    a = build_parser().parse_args(["launch", "com.android.settings", "--clear-task", "--request-id", "r1"])
    assert a.clear_task and a.request_id == "r1"
    a = build_parser().parse_args(["tap", "@e3", "--observation-id", "obs-1", "--force"])
    assert a.observation_id == "obs-1" and a.force
    a = build_parser().parse_args(["clear", "--into", "@e2"])
    assert a.into == "@e2"

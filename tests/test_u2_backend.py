"""Optional uiautomator2 backend: selection, fallback and setText read-back, without a phone."""

from __future__ import annotations

import io
import json

import pytest
from PIL import Image

from agent_galaxy import service as service_mod
from agent_galaxy import u2_backend
from agent_galaxy.cli import build_parser
from agent_galaxy.service import AndroidSession
from agent_galaxy.tree import field_text

FIELD = (84, 1191, 872, 1270)


def _xml(text: str, *, focused: bool = True) -> str:
    return (
        '<?xml version="1.0" encoding="UTF-8"?><hierarchy rotation="0">'
        '<node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.android.settings" '
        'clickable="false" bounds="[0,0][1080,2340]">'
        f'<node index="0" text="{text}" resource-id="com.android.settings.intelligence:id/search_src_text" '
        'class="android.widget.AutoCompleteTextView" package="com.android.settings" clickable="true" '
        f'focused="{str(focused).lower()}" bounds="[84,1191][872,1270]" />'
        '<node index="1" text="소프트웨어 정보" resource-id="" class="android.widget.TextView" '
        'package="com.android.settings" clickable="true" bounds="[42,400][500,480]" />'
        '</node></hierarchy>'
    )


def _png() -> bytes:
    buf = io.BytesIO()
    Image.new("RGB", (1080, 2340), "white").save(buf, format="PNG")
    return buf.getvalue()


class FakeDevice:
    serial = "fake-serial"

    def __init__(self) -> None:
        self.png = _png()
        self.typed: list[str] = []
        self.taps: list[tuple[int, int]] = []

    def screencap_png(self):
        return self.png

    def foreground_package(self):
        return "com.android.settings"

    def keyguard_showing(self):
        return False

    def screen_on(self):
        return True

    def tap(self, x, y):
        self.taps.append((x, y))

    def type_text(self, text):
        self.typed.append(text)
        return "input_text"


class FakeU2:
    """Stands in for the u2_backend functions the session calls."""

    def __init__(self, *, sticks: bool = True, dump_error: Exception | None = None) -> None:
        self.field = "검색"  # hint shown while empty
        self.sticks = sticks
        self.dump_error = dump_error
        self.calls: list[tuple] = []

    def install(self, monkeypatch) -> None:
        monkeypatch.setattr(u2_backend, "is_available", lambda: True)
        monkeypatch.setattr(u2_backend, "connect", lambda serial: self.calls.append(("connect", serial)))
        monkeypatch.setattr(u2_backend, "dump_hierarchy", self.dump_hierarchy)
        monkeypatch.setattr(u2_backend, "set_text", self.set_text)
        monkeypatch.setattr(u2_backend, "clear_text", self.clear_text)

    def dump_hierarchy(self, serial):
        self.calls.append(("dump",))
        if self.dump_error:
            raise self.dump_error
        return _xml(self.field)

    def set_text(self, serial, bounds, text, *, resource_id=None):
        self.calls.append(("set_text", bounds, text, resource_id))
        if self.sticks:
            self.field = text

    def clear_text(self, serial, bounds, *, resource_id=None):
        self.calls.append(("clear_text", bounds))
        self.field = "검색"


@pytest.fixture
def make_session(tmp_path, monkeypatch):
    monkeypatch.delenv("AGENT_GALAXY_BACKEND", raising=False)
    adb_dumps: list[int] = []

    def fake_capture_xml(dev, **kw):
        adb_dumps.append(1)
        return _xml("")

    monkeypatch.setattr(service_mod, "capture_xml", fake_capture_xml)

    def make(**kw) -> AndroidSession:
        s = AndroidSession(state_dir=tmp_path, **kw)
        s.policy.min_action_interval_ms = 0
        s._dev = FakeDevice()  # type: ignore[assignment]
        s.adb_dumps = adb_dumps  # type: ignore[attr-defined]
        return s

    return make


# --- backend selection --------------------------------------------------------
def test_auto_without_u2_uses_adb(make_session, monkeypatch):
    monkeypatch.setattr(u2_backend, "is_available", lambda: False)
    s = make_session()
    rec = s.observe(mode="tree")
    assert rec["backend"] == "adb" and s.adb_dumps == [1]
    assert "tree_ms" in rec["timings"]
    assert any(e["label"] == "소프트웨어 정보" for e in rec["elements"])


def test_forced_u2_without_package_errors(make_session, monkeypatch):
    monkeypatch.setattr(u2_backend, "is_available", lambda: False)
    with pytest.raises(u2_backend.U2Error):
        make_session(backend="u2").observe(mode="tree")


def test_auto_with_u2_uses_u2_tree(make_session, monkeypatch):
    FakeU2().install(monkeypatch)
    s = make_session()
    rec = s.observe(mode="tree")
    assert rec["backend"] == "u2" and s.adb_dumps == []
    assert json.loads(s._obs_file.read_text())["backend"] == "u2"


def test_auto_falls_back_to_adb_when_u2_dump_fails(make_session, monkeypatch):
    FakeU2(dump_error=RuntimeError("server gone")).install(monkeypatch)
    s = make_session()
    rec = s.observe(mode="tree")
    assert rec["backend"] == "adb"
    assert any("u2 tree failed" in n for n in rec["notes"])


def test_explicit_adb_never_touches_u2(make_session, monkeypatch):
    u2 = FakeU2()
    u2.install(monkeypatch)
    rec = make_session(backend="adb").observe(mode="tree")
    assert rec["backend"] == "adb" and u2.calls == []


def test_backend_from_env_and_validation(make_session, monkeypatch):
    monkeypatch.setenv("AGENT_GALAXY_BACKEND", "adb")
    assert make_session().backend == "adb"
    with pytest.raises(ValueError):
        make_session(backend="fastest")


# --- typing ----------------------------------------------------------------
def test_u2_set_text_korean_verified(make_session, monkeypatch):
    u2 = FakeU2()
    u2.install(monkeypatch)
    s = make_session(allow_control=True)
    rec = s.observe(mode="tree")
    ref = next(e["ref"] for e in rec["elements"] if (e.get("identifier") or "").endswith("search_src_text"))
    res = s.type_text("소프트웨어 정보", target=ref)
    assert res["method"] == "u2_set_text" and res["verified"] is True
    assert ("set_text", FIELD, "소프트웨어 정보", "com.android.settings.intelligence:id/search_src_text") in u2.calls
    assert s.dev.typed == []  # no IME / input text


def test_u2_read_back_mismatch_falls_back(make_session, monkeypatch):
    u2 = FakeU2(sticks=False)
    u2.install(monkeypatch)
    s = make_session(allow_control=True)
    rec = s.observe(mode="tree")
    ref = next(e["ref"] for e in rec["elements"] if (e.get("identifier") or "").endswith("search_src_text"))
    res = s.type_text("hello", target=ref)
    assert res["method"] == "input_text" and res["fallback_from"] == "u2_set_text"
    assert res["verified"] is False  # the fake field never shows the text
    assert ("clear_text", FIELD) in u2.calls  # emptied before the fallback types again
    assert s.dev.typed == ["hello"]


def test_u2_unavailable_types_like_before(make_session, monkeypatch):
    monkeypatch.setattr(u2_backend, "is_available", lambda: False)
    s = make_session(allow_control=True)
    res = s.type_text("hello")
    assert res["method"] == "input_text" and res["verified"] is None
    assert s.dev.typed == ["hello"]


def test_dry_run_types_nothing(make_session, monkeypatch):
    u2 = FakeU2()
    u2.install(monkeypatch)
    s = make_session(allow_control=True, dry_run=True)
    res = s.type_text("안녕")
    assert res["method"] is None and not any(c[0] == "set_text" for c in u2.calls)


# --- helpers ---------------------------------------------------------------------
def test_field_text_by_bounds_focus_and_id():
    xml = _xml("소프트웨어 정보")
    assert field_text(xml, FIELD) == "소프트웨어 정보"
    assert field_text(xml, None) == "소프트웨어 정보"  # focused field
    moved = (84, 1100, 872, 1180)
    assert field_text(xml, moved, "com.android.settings.intelligence:id/search_src_text") == "소프트웨어 정보"
    assert field_text(xml, moved) is None
    assert field_text(_xml("x", focused=False), None) is None


def test_is_available_tracks_import(monkeypatch):
    import importlib.util

    monkeypatch.setattr(importlib.util, "find_spec", lambda name: None)
    assert u2_backend.is_available() is False
    with pytest.raises(u2_backend.U2Error):
        u2_backend.connect("x")


def test_release_kills_only_when_running(monkeypatch):
    shells: list[str] = []

    class Dev:
        def __init__(self, serial):
            pass

        def shell(self, cmd, **kw):
            shells.append(cmd)
            return "12345\n" if cmd.startswith("pgrep") else ""

    import agent_galaxy.adb as adb_mod

    monkeypatch.setattr(adb_mod, "AdbDevice", Dev)
    assert u2_backend.release("x") is True
    assert shells[1].startswith("pkill -f 'uiautomator2[.]Console'")


def test_cli_backend_flag_both_positions():
    assert build_parser().parse_args(["observe", "--backend", "u2"]).backend == "u2"
    assert build_parser().parse_args(["--backend", "adb", "observe"]).backend == "adb"
    assert build_parser().parse_args(["observe"]).backend is None
    assert build_parser().parse_args(["release"]).cmd == "release"

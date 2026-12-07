"""Optional uiautomator2 backend: fast accessibility tree and IME-free text entry.

This is the only module that imports `uiautomator2` (`pip install 'agent-galaxy[fast]'`). Without it,
`is_available()` is False and the session keeps using plain `uiautomator dump` / `input text`.

Why: `uiautomator dump` starts a fresh UiAutomation connection on every call (~3 s on a Galaxy A35/A53).
uiautomator2 keeps an on-device server that answers the same dump in ~0.2-0.4 s, and its setText uses the
accessibility ACTION_SET_TEXT, so Korean / emoji go in without switching keyboards or building an IME APK.

The server is started detached (setsid nohup) so it outlives this process and the next CLI call reuses it.
While it runs it holds the UiAutomation connection and a plain `uiautomator dump` is killed; `release()`
stops it.
"""

from __future__ import annotations

import importlib.util
import os
import time
from typing import Any, Optional

SERVER_PORT = 9008  # uiautomator2's default on-device port
SERVER_CLASS = "com.github.uiautomator2.Console"
_SERVER_PATTERN = "uiautomator2[.]Console"  # bracket keeps pgrep from matching its own shell
FIELD_CLASSES = ("android.widget.EditText", "android.widget.AutoCompleteTextView")
NEAR_PX = 200  # a field that moved a little (keyboard animation) is still the same field

XYXY = tuple[int, int, int, int]

_devices: dict[str, Any] = {}


class U2Error(RuntimeError):
    pass


def is_available() -> bool:
    return importlib.util.find_spec("uiautomator2") is not None


def _server_alive(adb_dev: Any) -> bool:
    from uiautomator2 import core

    try:
        return core._http_request(adb_dev, SERVER_PORT, "GET", "/ping", timeout=2).content == b"pong"
    except Exception:
        return False


def _start_detached_server(serial: str) -> None:
    """Start the on-device server outside this process; uiautomator2 would tie it to our adb socket."""
    import adbutils
    from uiautomator2 import core, utils

    adb_dev = adbutils.adb.device(serial)
    if _server_alive(adb_dev):
        return
    apk = core.get_apk_path()
    with utils.with_package_resource("assets/u2.apk") as local:
        st = adb_dev.sync.stat(apk)
        if st.mtime is None or st.size != os.path.getsize(local):
            adb_dev.sync.push(str(local), apk)
    adb_dev.shell2(f"CLASSPATH={apk} setsid nohup app_process / {SERVER_CLASS} -p {SERVER_PORT} "
                   ">/dev/null 2>&1 </dev/null &", v2=True, timeout=10)
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        if _server_alive(adb_dev):
            return
        time.sleep(0.25)
    # not up: uiautomator2.connect() below starts its own (attached) server instead


def connect(serial: str) -> Any:
    """Connected `uiautomator2.Device` for `serial` (cached per process)."""
    if not is_available():
        raise U2Error("uiautomator2 not installed: pip install 'agent-galaxy[fast]'")
    d = _devices.get(serial)
    if d is not None:
        return d
    import uiautomator2

    try:
        _start_detached_server(serial)
    except Exception:
        pass
    try:
        d = uiautomator2.connect(serial)
    except Exception as exc:
        raise U2Error(f"uiautomator2 could not connect to {serial}: {exc}") from exc
    _devices[serial] = d
    return d


def dump_hierarchy(serial: str) -> str:
    """Active-window hierarchy XML, same scope and shape as `uiautomator dump --compressed`.

    Without root_in_active uiautomator2 also dumps the status bar, keyboard and launcher windows,
    which would renumber every @eN compared with the adb backend.
    """
    return connect(serial).dump_hierarchy(compressed=True, root_in_active=True)


def _bounds_of(info: dict) -> Optional[XYXY]:
    b = info.get("bounds") or {}
    got = (b.get("left"), b.get("top"), b.get("right"), b.get("bottom"))
    return None if None in got else tuple(int(v) for v in got)  # type: ignore[return-value]


def _find_field(d: Any, bounds: Optional[XYXY], resource_id: Optional[str]) -> Any:
    """The text field at `bounds` (or the focused one). Never another field further away."""
    if bounds is None:
        focused = d(focused=True)
        if focused.exists and focused.info.get("className") in FIELD_CLASSES + ("android.widget.MultiAutoCompleteTextView",):
            return focused
        raise U2Error("no focused text field")
    selectors = ([d(resourceId=resource_id)] if resource_id else []) + [d(className=c) for c in FIELD_CLASSES]
    cx, cy = (bounds[0] + bounds[2]) / 2, (bounds[1] + bounds[3]) / 2
    near: list[tuple[float, Any]] = []
    for sel in selectors:
        for i in range(sel.count):
            el = sel[i]
            got = _bounds_of(el.info)
            if got is None:
                continue
            if got == bounds:
                return el
            near.append((abs((got[0] + got[2]) / 2 - cx) + abs((got[1] + got[3]) / 2 - cy), el))
    near = [n for n in near if n[0] <= NEAR_PX]
    if not near:
        raise U2Error(f"no text field at {bounds}")
    return min(near, key=lambda n: n[0])[1]


def set_text(serial: str, bounds: Optional[XYXY], text: str, *, resource_id: Optional[str] = None) -> None:
    """Replace the field's content via ACTION_SET_TEXT (Unicode-safe, keyboard untouched)."""
    _find_field(connect(serial), bounds, resource_id).set_text(text)


def clear_text(serial: str, bounds: Optional[XYXY], *, resource_id: Optional[str] = None) -> None:
    _find_field(connect(serial), bounds, resource_id).clear_text()


def release(serial: str) -> bool:
    """Stop the on-device server so plain `uiautomator dump` works again. True if one was running."""
    from agent_galaxy.adb import AdbDevice

    _devices.pop(serial, None)
    dev = AdbDevice(serial)
    out = dev.shell(f"pgrep -f '{_SERVER_PATTERN}' || true").split()
    if out:
        dev.shell(f"pkill -f '{_SERVER_PATTERN}' || true")
    return bool(out)

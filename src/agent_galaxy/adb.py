"""Thin ADB backend: device listing, screen capture, input injection, app control.

Works over USB or Wireless ADB Debugging (`adb pair` / `adb connect`) on any host with platform-tools.
"""

from __future__ import annotations

import base64
import os
import re
import shlex
import shutil
import subprocess
from dataclasses import dataclass
from typing import Optional


class AdbError(RuntimeError):
    pass


def adb_path() -> str:
    explicit = os.environ.get("AGENT_GALAXY_ADB", "").strip()
    if explicit:
        return explicit
    found = shutil.which("adb")
    if not found:
        raise AdbError("adb not found. Install Android platform-tools or set AGENT_GALAXY_ADB.")
    return found


def _run(args: list[str], *, timeout: float = 20.0, input_bytes: Optional[bytes] = None) -> bytes:
    try:
        proc = subprocess.run(args, capture_output=True, timeout=timeout, input=input_bytes, check=False)
    except subprocess.TimeoutExpired as exc:
        raise AdbError(f"adb timed out: {' '.join(args[1:])}") from exc
    if proc.returncode != 0:
        msg = (proc.stderr or proc.stdout).decode("utf-8", "replace").strip()
        raise AdbError(f"adb failed ({proc.returncode}): {' '.join(args[1:])}: {msg}")
    return proc.stdout


@dataclass
class DeviceInfo:
    serial: str
    state: str
    model: str = ""
    transport: str = ""

    def to_dict(self) -> dict:
        return {"serial": self.serial, "state": self.state, "model": self.model, "transport": self.transport}


def list_devices() -> list[DeviceInfo]:
    out = _run([adb_path(), "devices", "-l"]).decode("utf-8", "replace")
    devices: list[DeviceInfo] = []
    for line in out.splitlines()[1:]:
        line = line.strip()
        if not line or line.startswith("*"):
            continue
        parts = line.split()
        serial, state = parts[0], parts[1] if len(parts) > 1 else "unknown"
        kv = dict(p.split(":", 1) for p in parts[2:] if ":" in p)
        transport = "wifi" if ":" in serial or "._adb-tls-connect" in serial else ("emulator" if serial.startswith("emulator-") else "usb")
        devices.append(DeviceInfo(serial, state, kv.get("model", ""), transport))
    return devices


def _hw_serial(transport_serial: str) -> str:
    try:
        # `adb get-serialno` echoes the transport name over Wi-Fi; the hardware serial is a system prop.
        hw = _run([adb_path(), "-s", transport_serial, "shell", "getprop ro.serialno"], timeout=5.0).decode().strip()
        return hw or transport_serial
    except AdbError:
        return transport_serial


def pick_default_serial() -> str:
    """Choose a device when none is given.

    One phone often shows up twice over Wi-Fi (`ip:port` and the mDNS `adb-XXXX._adb-tls-connect` name);
    those collapse by hardware serial. Physical devices win over emulators.
    """
    online = [d for d in list_devices() if d.state == "device"]
    if not online:
        connect_paired_devices()
        online = [d for d in list_devices() if d.state == "device"]
    if not online:
        raise AdbError("no Android device connected. USB: plug in and allow debugging. "
                       "Wi-Fi: `agent-galaxy connect` (after a one-time `adb pair`).")
    groups: dict[str, list[DeviceInfo]] = {}
    for d in online:
        groups.setdefault(_hw_serial(d.serial), []).append(d)
    physical = {k: v for k, v in groups.items() if not all(d.transport == "emulator" for d in v)}
    pool = physical or groups
    if len(pool) > 1:
        raise AdbError(f"multiple devices connected, pass --serial: {[v[0].serial for v in pool.values()]}")
    candidates = next(iter(pool.values()))
    # prefer plain ip:port / usb over the mDNS alias (shorter, stable within a session)
    candidates.sort(key=lambda d: ("._adb-tls-connect" in d.serial, d.serial))
    return candidates[0].serial


def connect_paired_devices() -> list[str]:
    """Reconnect to already-paired phones via mDNS (wireless debugging port changes on every toggle/reboot)."""
    try:
        out = _run([adb_path(), "mdns", "services"], timeout=10.0).decode("utf-8", "replace")
    except AdbError:
        return []
    connected = []
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 3 and parts[1].startswith("_adb-tls-connect"):
            addr = parts[2]
            try:
                res = _run([adb_path(), "connect", addr], timeout=10.0).decode().strip()
                if "connected" in res:
                    connected.append(addr)
            except AdbError:
                pass
    return connected


_KEYCODES = {
    "home": "KEYCODE_HOME",
    "back": "KEYCODE_BACK",
    "enter": "KEYCODE_ENTER",
    "return": "KEYCODE_ENTER",
    "backspace": "KEYCODE_DEL",
    "delete": "KEYCODE_FORWARD_DEL",
    "tab": "KEYCODE_TAB",
    "escape": "KEYCODE_ESCAPE",
    "esc": "KEYCODE_ESCAPE",
    "space": "KEYCODE_SPACE",
    "up": "KEYCODE_DPAD_UP",
    "down": "KEYCODE_DPAD_DOWN",
    "left": "KEYCODE_DPAD_LEFT",
    "right": "KEYCODE_DPAD_RIGHT",
    "app_switch": "KEYCODE_APP_SWITCH",
    "recents": "KEYCODE_APP_SWITCH",
    "power": "KEYCODE_POWER",
    "volume_up": "KEYCODE_VOLUME_UP",
    "volume_down": "KEYCODE_VOLUME_DOWN",
    "mute": "KEYCODE_VOLUME_MUTE",
    "menu": "KEYCODE_MENU",
    "search": "KEYCODE_SEARCH",
}
ALLOWED_KEYS = frozenset(_KEYCODES)

IME_HELPER_PACKAGE = "com.callstack.agentdevice.imehelper"
IME_HELPER_SERVICE = f"{IME_HELPER_PACKAGE}/.TestInputMethodService"
IME_ACTION_TEXT = f"{IME_HELPER_PACKAGE}.ACTION_INPUT_TEXT_B64"
IME_ACTION_CLEAR = f"{IME_HELPER_PACKAGE}.ACTION_CLEAR_TEXT"

# am start -f: FLAG_ACTIVITY_NEW_TASK | FLAG_ACTIVITY_CLEAR_TASK
LAUNCH_FLAGS_CLEAR_TASK = 0x10000000 | 0x00008000

_KEYGUARD_TRUE = re.compile(r"\b(?:isKeyguardShowing|mShowingLockscreen|mIsShowing)=true\b")
_CALL_STATE = re.compile(r"mCallState=(\d+)")


def parse_keyguard_showing(dumpsys: str) -> bool:
    """Lock screen up? `mIsShowing` comes from the window policy's KeyguardStateMonitor (One UI 8.5)."""
    return bool(_KEYGUARD_TRUE.search(dumpsys))


def parse_in_call(dumpsys: str) -> bool:
    """`dumpsys telephony.registry` prints one mCallState per SIM: 0 idle, 1 ringing, 2 off-hook."""
    return any(v != "0" for v in _CALL_STATE.findall(dumpsys))


class AdbDevice:
    def __init__(self, serial: Optional[str] = None) -> None:
        if serial is None:
            serial = os.environ.get("ANDROID_SERIAL") or None
        if serial is None:
            serial = pick_default_serial()
        self.serial = serial

    # --- raw -------------------------------------------------------------
    def adb(self, *args: str, timeout: float = 20.0, input_bytes: Optional[bytes] = None) -> bytes:
        return _run([adb_path(), "-s", self.serial, *args], timeout=timeout, input_bytes=input_bytes)

    def shell(self, cmd: str, *, timeout: float = 20.0) -> str:
        return self.adb("shell", cmd, timeout=timeout).decode("utf-8", "replace")

    # --- info ------------------------------------------------------------
    def screen_size(self) -> tuple[int, int]:
        out = self.shell("wm size")
        m = re.search(r"Override size:\s*(\d+)x(\d+)", out) or re.search(r"Physical size:\s*(\d+)x(\d+)", out)
        if not m:
            raise AdbError(f"cannot parse wm size: {out!r}")
        return int(m.group(1)), int(m.group(2))

    def sdk_int(self) -> int:
        return int(self.shell("getprop ro.build.version.sdk").strip() or 0)

    def foreground_package(self) -> Optional[str]:
        out = self.shell("dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity' | head -n 2")
        m = re.search(r"\s([A-Za-z0-9_.]+)/[A-Za-z0-9_.$]+", out)
        if m:
            return m.group(1)
        out = self.shell("dumpsys window | grep -E 'mCurrentFocus|mFocusedApp' | head -n 2")
        m = re.search(r"\s([A-Za-z0-9_.]+)/", out)
        return m.group(1) if m else None

    def keyboard_shown(self) -> bool:
        out = self.shell("dumpsys input_method | grep -E 'mInputShown=|isInputShown' | head -n 2")
        return "mInputShown=true" in out or "isInputShown=true" in out

    def keyguard_showing(self) -> bool:
        # One UI 8.5 / Android 16 can drop the window-level flags while the policy's KeyguardStateMonitor
        # still reports the lock screen, so read both and treat either as locked.
        out = self.shell(
            "dumpsys window policy | grep -E 'mIsShowing=|isKeyguardShowing=|mShowingLockscreen='; "
            "dumpsys window | grep -E 'isKeyguardShowing=|mShowingLockscreen=' | head -n 3"
        )
        return parse_keyguard_showing(out)

    def in_call(self) -> bool:
        """True while any SIM (dual-SIM included) is ringing or off-hook."""
        return parse_in_call(self.shell("dumpsys telephony.registry | grep mCallState= || true"))

    def screen_on(self) -> bool:
        out = self.shell("dumpsys power | grep -E 'mWakefulness=|Display Power: state=' | head -n 2")
        return "Awake" in out or "state=ON" in out

    def list_packages(self, *, third_party: bool = True) -> list[str]:
        out = self.shell("pm list packages" + (" -3" if third_party else ""))
        return sorted(line.split(":", 1)[1].strip() for line in out.splitlines() if line.startswith("package:"))

    def package_installed(self, package: str) -> bool:
        return f"package:{package}" in self.shell(f"pm list packages {shlex.quote(package)}")

    # --- capture ---------------------------------------------------------
    def screencap_png(self) -> bytes:
        data = self.adb("exec-out", "screencap", "-p", timeout=30.0)
        if not data.startswith(b"\x89PNG"):
            raise AdbError("screencap did not return a PNG (screen may be secure/FLAG_SECURE or device locked)")
        return data

    # --- input -----------------------------------------------------------
    def tap(self, x: int, y: int) -> None:
        self.shell(f"input tap {int(x)} {int(y)}")

    def long_press(self, x: int, y: int, duration_ms: int = 800) -> None:
        self.shell(f"input swipe {int(x)} {int(y)} {int(x)} {int(y)} {int(duration_ms)}")

    def swipe(self, x1: int, y1: int, x2: int, y2: int, duration_ms: int = 350) -> None:
        self.shell(f"input swipe {int(x1)} {int(y1)} {int(x2)} {int(y2)} {int(duration_ms)}")

    def key(self, name: str) -> None:
        code = _KEYCODES.get(name.lower())
        if code is None:
            raise AdbError(f"unsupported key {name!r}; allowed: {sorted(_KEYCODES)}")
        self.shell(f"input keyevent {code}")

    def type_text(self, text: str) -> str:
        """Type text. ASCII uses `input text`; anything else needs the IME helper (Unicode-safe)."""
        if self.package_installed(IME_HELPER_PACKAGE):
            self._ime_type(text)
            return "ime_helper"
        if text.isascii() and "\n" not in text:
            escaped = text.replace("\\", "\\\\")
            for ch in " ()<>|;&*~\"'`$?#!":
                escaped = escaped.replace(ch, "\\" + ch)
            escaped = escaped.replace("\\ ", "%s")
            self.shell(f"input text {escaped}")
            return "input_text"
        raise AdbError(
            "non-ASCII text needs the IME helper APK. Run `agent-galaxy setup-ime --apk <path>` first "
            "(agent-device android/ime-helper)."
        )

    def _ime_type(self, text: str) -> None:
        b64 = base64.b64encode(text.encode("utf-8")).decode("ascii")
        self._with_helper_ime(lambda: self._ime_broadcast(f"-a {IME_ACTION_TEXT} --es text {b64}", "type"))

    def _with_helper_ime(self, fn) -> None:
        """Switch to the helper IME, run `fn`, then restore the previous IME."""
        import time

        current = self.shell("settings get secure default_input_method").strip()
        switched = current != IME_HELPER_SERVICE
        if switched:
            self.shell(f"ime enable {IME_HELPER_SERVICE}")
            self.shell(f"ime set {IME_HELPER_SERVICE}")
        try:
            fn()
        finally:
            if switched and current and current != "null":
                time.sleep(0.2)
                self.shell(f"ime set {shlex.quote(current)}")

    def _ime_broadcast(self, intent_args: str, what: str) -> None:
        """Broadcast to the helper until it commits.

        The helper's receiver lives in the IME process, so right after `ime set` there is no receiver yet
        (am broadcast result=0) or no input connection (result=3). Retry on those; result=1 = committed.
        dumpsys field names differ across Android versions (API 35 mHaveConnection vs API 36
        hasMainConnection), so binding state is read from the helper's own result code instead.
        """
        import time

        deadline = time.monotonic() + 5.0
        while True:
            res = self.shell(f"am broadcast -p {IME_HELPER_PACKAGE} {intent_args}")
            m = re.search(r"result=(\d+)", res)
            code = int(m.group(1)) if m else -1
            if code == 1:
                return
            if code not in (0, 3) or time.monotonic() > deadline:
                reason = {0: "IME not bound", 3: "no focused text field"}.get(code, res.strip())
                raise AdbError(f"IME helper could not {what} (result={code}: {reason})")
            time.sleep(0.25)

    def clear_text_via_ime(self) -> None:
        self.shell(f"am broadcast -p {IME_HELPER_PACKAGE} -a {IME_ACTION_CLEAR}")

    def clear_text(self) -> str:
        """Empty the focused text field. IME helper when installed, otherwise select-all + delete keys."""
        if self.package_installed(IME_HELPER_PACKAGE):
            self._with_helper_ime(lambda: self._ime_broadcast(f"-a {IME_ACTION_CLEAR}", "clear"))
            return "ime_helper"
        if self.sdk_int() >= 33:  # `input keycombination` exists from Android 13
            self.shell("input keycombination KEYCODE_CTRL_LEFT KEYCODE_A && input keyevent KEYCODE_DEL")
        else:
            self.shell("input keyevent KEYCODE_MOVE_END && input keyevent " + " ".join(["KEYCODE_DEL"] * 64))
        return "keys"

    def install_apk(self, path: str) -> None:
        self.adb("install", "-r", path, timeout=180.0)

    # --- apps ------------------------------------------------------------
    def launch(self, package: str, *, clear_task: bool = False) -> None:
        """Resolve the LAUNCHER activity and start it (monkey fails on some builds: no SYS_KEYS).

        clear_task: force-stop first and start with NEW_TASK|CLEAR_TASK, so the app opens on its first
        screen instead of wherever it was left (a half-written post, a deep settings page, ...).
        """
        q = shlex.quote(package)
        out = self.shell(f"cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER {q}")
        comp = next((ln.strip() for ln in reversed(out.splitlines()) if "/" in ln), "")
        if not comp:
            raise AdbError(f"no launcher activity for {package}: {out.strip()}")
        if clear_task:
            self.force_stop(package)
            res = self.shell(f"am start -f {LAUNCH_FLAGS_CLEAR_TASK:#x} -n {shlex.quote(comp)}")
        else:
            res = self.shell(f"am start -n {shlex.quote(comp)}")
        if "Error" in res:
            raise AdbError(f"cannot launch {package}: {res.strip()}")

    def force_stop(self, package: str) -> None:
        self.shell(f"am force-stop {shlex.quote(package)}")

"""Android accessibility tree capture (uiautomator XML) -> UiElement list."""

from __future__ import annotations

import re
import xml.etree.ElementTree as ET
from typing import Optional

from agent_android.adb import AdbDevice, AdbError
from agent_android.elements import Bounds, UiElement

_BOUNDS_RE = re.compile(r"\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]")
_DUMP_PATH = "/sdcard/agent-android-window.xml"

_ROLE_BY_CLASS = (
    ("EditText", "input"),
    ("AutoCompleteTextView", "input"),
    ("Switch", "toggle"),
    ("ToggleButton", "toggle"),
    ("CheckBox", "checkbox"),
    ("RadioButton", "radio"),
    ("SeekBar", "slider"),
    ("Button", "button"),
    ("ImageButton", "button"),
    ("Tab", "tab"),
    ("ImageView", "image"),
    ("TextView", "text"),
)


def capture_xml(dev: AdbDevice, *, timeout: float = 25.0) -> str:
    """Run `uiautomator dump` and return the XML. Falls back to stdout dump on devices without /sdcard."""
    out = dev.shell(f"uiautomator dump --compressed {_DUMP_PATH} >/dev/null 2>&1; cat {_DUMP_PATH}; rm -f {_DUMP_PATH}", timeout=timeout)
    start = out.find("<?xml")
    if start < 0:
        start = out.find("<hierarchy")
    if start < 0:
        raise AdbError(f"uiautomator dump returned no XML: {out[:200]!r}")
    end = out.rfind("</hierarchy>")
    return out[start : end + len("</hierarchy>")] if end >= 0 else out[start:]


def _parse_bounds(raw: str) -> Optional[Bounds]:
    m = _BOUNDS_RE.search(raw or "")
    if not m:
        return None
    x1, y1, x2, y2 = (int(v) for v in m.groups())
    if x2 <= x1 or y2 <= y1:
        return None
    return Bounds(x1, y1, x2 - x1, y2 - y1)


def _role(cls: str, clickable: bool, checkable: bool) -> str:
    short = cls.rsplit(".", 1)[-1]
    for needle, role in _ROLE_BY_CLASS:
        if needle in short:
            if role in ("text", "image") and clickable:
                return "button"
            return role
    if checkable:
        return "toggle"
    return "button" if clickable else "group"


def parse_tree(xml_text: str, *, screen_w: int, screen_h: int) -> list[UiElement]:
    """Keep nodes an agent can act on or read: interactive, or carrying text / content-desc.

    Clickable containers without their own text inherit the joined text of their descendants
    (common in Compose/RecyclerView rows), and those descendants are then dropped to avoid
    duplicate targets for the same row.
    """
    root = ET.fromstring(xml_text)
    out: list[UiElement] = []

    def node_text(n: ET.Element) -> str:
        return (n.get("text") or "").strip() or (n.get("content-desc") or "").strip()

    def descendant_text(n: ET.Element, limit: int = 4) -> str:
        parts: list[str] = []
        for d in n.iter("node"):
            if d is n:
                continue
            t = node_text(d)
            if t and t not in parts:
                parts.append(t)
            if len(parts) >= limit:
                break
        return " ".join(parts)

    def visit(n: ET.Element, covered: bool) -> None:
        if n.tag == "node":
            b = _parse_bounds(n.get("bounds", ""))
            visible = b is not None and b.x < screen_w and b.y < screen_h and b.x2 > 0 and b.y2 > 0
            clickable = n.get("clickable") == "true" or n.get("long-clickable") == "true"
            checkable = n.get("checkable") == "true"
            editable = "EditText" in (n.get("class") or "")
            scrollable = n.get("scrollable") == "true"
            own = node_text(n)
            interactive = clickable or checkable or editable
            if visible and not interactive and b.area > 0.4 * screen_w * screen_h:  # type: ignore[union-attr]
                visible = False  # full-screen containers (launcher root, dialogs) are noise, not targets
            if visible and (interactive or (own and not covered)):
                label = own or (descendant_text(n) if interactive else "")
                if not label and scrollable and not clickable:
                    label = ""
                if label or interactive:
                    cls = n.get("class") or ""
                    attrs = {k: True for k in ("checked", "selected", "focused", "password") if n.get(k) == "true"}
                    if scrollable:
                        attrs["scrollable"] = True
                    if n.get("enabled") == "false":
                        attrs["disabled"] = True
                    out.append(
                        UiElement(
                            ref="@e0",
                            label=label or "ICON",
                            bounds=b,  # type: ignore[arg-type]
                            role=_role(cls, clickable, checkable),
                            identifier=(n.get("resource-id") or None),
                            value=(n.get("text") or None) if editable else None,
                            confidence=100.0,
                            source="tree",
                            attrs={"class": cls.rsplit(".", 1)[-1], "package": n.get("package", ""), **attrs},
                        )
                    )
                    covered = covered or (interactive and bool(label) and not own)
        for child in n:
            visit(child, covered)

    visit(root, False)
    return out

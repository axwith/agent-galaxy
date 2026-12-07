"""Android accessibility tree capture (uiautomator XML) -> UiElement list."""

from __future__ import annotations

import re
import xml.etree.ElementTree as ET
from typing import Optional

from agent_galaxy.adb import AdbDevice, AdbError
from agent_galaxy.elements import Bounds, UiElement

_BOUNDS_RE = re.compile(r"\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]")
_DUMP_PATH = "/sdcard/agent-galaxy-window.xml"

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
        # The dump's own output is discarded, so an empty result is the usual sign that another UiAutomation
        # client (a uiautomator2 server) killed it.
        hint = (" (another UiAutomation client such as a uiautomator2 server may hold the connection; "
                "`agent-galaxy release` frees it)" if not out.strip() or "Killed" in out else "")
        raise AdbError(f"uiautomator dump returned no XML: {out[:200]!r}{hint}")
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


def field_text(xml_text: str, bounds: Optional[tuple[int, int, int, int]], identifier: Optional[str] = None) -> Optional[str]:
    """Current text of the field at `bounds` (x1, y1, x2, y2), or of the focused field when bounds is None.

    Read from a fresh dump rather than the field's getText(): some apps answer getText with the
    previous value for a moment after setText. Falls back to the only node with `identifier`.
    """
    root = ET.fromstring(xml_text)
    by_id = []
    for n in root.iter("node"):
        b = _parse_bounds(n.get("bounds", ""))
        if b is None:
            continue
        if bounds is None:
            if n.get("focused") == "true" and "Text" in (n.get("class") or ""):
                return n.get("text") or ""
            continue
        if (b.x, b.y, b.x2, b.y2) == tuple(bounds):
            if n.get("class", "").endswith(("EditText", "AutoCompleteTextView")) or n.get("resource-id") == identifier:
                return n.get("text") or ""
        if identifier and n.get("resource-id") == identifier:
            by_id.append(n)
    if len(by_id) == 1:
        return by_id[0].get("text") or ""
    return None

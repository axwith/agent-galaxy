"""MCP stdio server exposing observe / tap / swipe / type / key / launch with the same safety policy.

Control stays read-only unless the server is started with --allow-control (or AGENT_GALAXY_ALLOW_CONTROL=1);
the model cannot flip that from inside a tool call. There is deliberately no resume tool either: a human
`agent-galaxy pause` can only be lifted by the human.
"""

from __future__ import annotations

import argparse
import base64
import functools
import io
from typing import Any, Optional

from mcp.types import ImageContent, TextContent  # module level: FastMCP resolves string annotations here

from agent_galaxy.policy import ControlPolicyError
from agent_galaxy.service import AndroidSession


def _inline_image(path: str, max_dim: int = 1024) -> str:
    from PIL import Image

    with Image.open(path) as im:
        im = im.convert("RGB")
        im.thumbnail((max_dim, max_dim))
        buf = io.BytesIO()
        im.save(buf, format="JPEG", quality=80)
    return base64.b64encode(buf.getvalue()).decode("ascii")


def build_server(session: AndroidSession):
    from mcp.server.fastmcp import FastMCP

    mcp = FastMCP("agent-galaxy")

    def guarded(fn):
        @functools.wraps(fn)
        def wrapper(*a, **kw):
            try:
                return fn(*a, **kw)
            except ControlPolicyError as exc:
                return exc.to_dict()
            except Exception as exc:  # surface as tool result, never crash the server
                return {"error": type(exc).__name__, "message": str(exc)}
        return wrapper

    @mcp.tool()
    def android_observe(mode: str = "auto", som: bool = True, include_image: bool = True) -> list[TextContent | ImageContent]:
        """Capture the screen and return numbered UI targets (@eN = badge 000N). mode: auto|tree|vision."""
        try:
            rec = session.observe(mode=mode, som=som)
        except ControlPolicyError as exc:
            import json as _json

            return [TextContent(type="text", text=_json.dumps(exc.to_dict(), ensure_ascii=False))]
        lines = [f"{rec['observation_id']} fg={rec.get('foreground_package')} {rec['geometry']}"]
        for el in rec["elements"]:
            lines.append(f"{int(el['ref'][2:]):04d} {el['ref']} {el['role']} {el['label'][:60]!r} @{el['center']['x']},{el['center']['y']}")
        out: list[TextContent | ImageContent] = [TextContent(type="text", text="\n".join(lines))]
        if include_image:
            img_path = rec.get("som_path") or rec["screenshot_path"]
            out.append(ImageContent(type="image", data=_inline_image(img_path), mimeType="image/jpeg"))
        return out

    @mcp.tool()
    @guarded
    def android_tap(target: str = "", find: str = "", long_press: bool = False, confirm_risky: bool = False,
                    observation_id: Optional[str] = None, force: bool = False, request_id: Optional[str] = None) -> dict:
        """Tap a target from the last observation ('@e4', '0004', 'x,y'), or pass `find` with a description
        ("검색 버튼", "settings gear icon") to let the local UI-Venus model locate it on the current screen.

        Pass the observation_id you planned on; a newer observation or a different app in front is refused
        as STALE_OBSERVATION (force=True accepts an app change). request_id makes retries safe."""
        if find:
            return session.tap_find(find, long=long_press, confirm_risky=confirm_risky, force=force,
                                    request_id=request_id)
        if not target:
            return {"error": "INVALID_PARAMS", "message": "give target or find"}
        return session.tap(target, long=long_press, confirm_risky=confirm_risky, observation_id=observation_id,
                           force=force, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_locate(instruction: str) -> dict:
        """Read-only: where is the described element on the current screen? Returns pixel x,y (UI-Venus)."""
        return session.locate(instruction)

    @mcp.tool()
    @guarded
    def android_swipe(spec: str, duration_ms: int = 350, request_id: Optional[str] = None) -> dict:
        """Swipe 'up'|'down'|'left'|'right' or 'x1,y1,x2,y2'."""
        return session.swipe(spec, duration_ms=duration_ms, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_type(text: str, target: Optional[str] = None, observation_id: Optional[str] = None,
                     force: bool = False, request_id: Optional[str] = None) -> dict:
        """Type text into the focused field (or tap `target` first). Unicode needs the IME helper."""
        return session.type_text(text, target=target, observation_id=observation_id, force=force, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_clear(target: Optional[str] = None, observation_id: Optional[str] = None, force: bool = False,
                      request_id: Optional[str] = None) -> dict:
        """Empty the focused text field (or tap `target` first)."""
        return session.clear_text(target=target, observation_id=observation_id, force=force, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_key(key: str, confirm_risky: bool = False, request_id: Optional[str] = None) -> dict:
        """Press back, home, enter, recents, backspace, tab, volume_up/down, ...

        Enter inside a messenger may send the message and needs confirm_risky after the owner approves."""
        return session.press_key(key, confirm_risky=confirm_risky, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_launch(package: str, confirm_risky: bool = False, clear_task: bool = False,
                       request_id: Optional[str] = None) -> dict:
        """Launch an app by package name. clear_task=True restarts it on its first screen."""
        return session.launch(package, confirm_risky=confirm_risky, clear_task=clear_task, request_id=request_id)

    @mcp.tool()
    @guarded
    def android_status() -> dict:
        """Device, lock and policy status."""
        return session.status()

    @mcp.tool()
    @guarded
    def android_wait_auth(timeout_s: float = 120.0) -> dict:
        """Hand off to the human for PIN/biometrics and wait until unlocked. Never enter credentials yourself."""
        return session.wait_auth(timeout_s=timeout_s)

    @mcp.tool()
    @guarded
    def android_wait_stable(timeout_s: float = 5.0) -> dict:
        """Wait until the screen stops changing."""
        return session.wait_stable(timeout_s=timeout_s)

    return mcp


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(prog="agent-galaxy-mcp")
    p.add_argument("-s", "--serial")
    p.add_argument("--allow-control", action="store_true")
    p.add_argument("--dry-run", action="store_true")
    a = p.parse_args(argv)
    build_server(AndroidSession(a.serial, allow_control=a.allow_control, dry_run=a.dry_run)).run()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

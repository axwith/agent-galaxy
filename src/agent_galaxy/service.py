"""High-level session: observe (tree + optional vision + SoM), ref resolution, gated actions."""

from __future__ import annotations

import hashlib
import json
import os
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Optional

from agent_galaxy.adb import AdbDevice
from agent_galaxy.elements import UiElement, normalize_ref, renumber
from agent_galaxy.fuse import fuse, tree_coverage_gap
from agent_galaxy.policy import ControlPolicy, ControlPolicyError
from agent_galaxy.tree import capture_xml, parse_tree

MAX_REMEMBERED_REQUESTS = 500


def _label_at_tap_point(el: dict[str, Any], elements: list[dict[str, Any]],
                        point: Optional[tuple[int, int]] = None) -> Optional[str]:
    """Label to risk-check for a tap at `point` (default: the element's centre).

    A clickable container inherits its children's text, so Settings' search bar reads "검색 음성 검색"
    because the mic button sits inside it. Text that belongs to another target nested inside this one,
    away from the tap point, is not what the tap hits; drop it before the keyword check.
    """
    label = el.get("label")
    b = el.get("bounds")
    if not label or not b:
        return label
    cx, cy = point if point else (el["center"]["x"], el["center"]["y"])
    for other in elements:
        ob = other.get("bounds")
        olabel = other.get("label") or ""
        if other is el or not ob or not olabel or olabel not in label:
            continue
        inside = (ob["x"] >= b["x"] and ob["y"] >= b["y"] and ob["x"] + ob["width"] <= b["x"] + b["width"]
                  and ob["y"] + ob["height"] <= b["y"] + b["height"])
        under_tap = ob["x"] <= cx <= ob["x"] + ob["width"] and ob["y"] <= cy <= ob["y"] + ob["height"]
        if inside and not under_tap and ob["width"] * ob["height"] < b["width"] * b["height"]:
            label = " ".join(label.replace(olabel, " ").split())
    return label or el.get("label")


def default_state_dir() -> Path:
    explicit = os.environ.get("AGENT_GALAXY_STATE_DIR", "").strip()
    if explicit:
        return Path(explicit).expanduser()
    base = os.environ.get("XDG_STATE_HOME", "").strip()
    return (Path(base).expanduser() if base else Path.home() / ".local" / "state") / "agent-galaxy"


class AndroidSession:
    def __init__(
        self,
        serial: Optional[str] = None,
        *,
        allow_control: bool = False,
        dry_run: bool = False,
        state_dir: Optional[Path] = None,
    ) -> None:
        self.state_dir = Path(state_dir) if state_dir else default_state_dir()
        self.state_dir.mkdir(parents=True, exist_ok=True)
        os.chmod(self.state_dir, 0o700)
        self.policy = ControlPolicy.from_flags(allow_control=allow_control, dry_run=dry_run, state_dir=self.state_dir)
        self._serial = serial
        self._dev: Optional[AdbDevice] = None

    @property
    def dev(self) -> AdbDevice:
        if self._dev is None:
            self._dev = AdbDevice(self._serial)
        return self._dev

    @property
    def _obs_file(self) -> Path:
        return self.state_dir / f"observation-{self.dev.serial.replace(':', '_').replace('/', '_')}.json"

    # --- observe --------------------------------------------------------
    def observe(self, *, mode: str = "auto", som: bool = False, out_dir: Optional[Path] = None) -> dict[str, Any]:
        """mode: tree | vision | auto (tree + vision fusion when vision extras are installed) | none."""
        self.policy.check_action("observe")
        t0 = time.perf_counter()
        png = self.dev.screencap_png()
        t_cap = time.perf_counter()
        out_dir = Path(out_dir) if out_dir else self.state_dir / "captures"
        out_dir.mkdir(parents=True, exist_ok=True)
        sha = hashlib.sha256(png).hexdigest()
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%f")[:-3]
        shot = out_dir / f"{stamp}.png"
        shot.write_bytes(png)

        from PIL import Image

        with Image.open(shot) as im:
            width, height = im.size

        timings: dict[str, float] = {"capture_ms": round((t_cap - t0) * 1000, 1)}
        tree_els: list[UiElement] = []
        vision_els: list[UiElement] = []
        notes: list[str] = []

        if mode in ("tree", "auto"):
            t = time.perf_counter()
            for attempt in range(3):
                try:
                    tree_els = parse_tree(capture_xml(self.dev), screen_w=width, screen_h=height)
                except Exception as exc:  # tree can fail on secure/animating windows; vision still works
                    notes.append(f"tree capture failed: {exc}")
                    break
                # The tree takes ~2-3s; if the screen moved meanwhile, screenshot and tree disagree.
                png2 = self.dev.screencap_png()
                if hashlib.sha256(png2).hexdigest() == sha:
                    break
                png, sha = png2, hashlib.sha256(png2).hexdigest()
                shot.write_bytes(png)
                notes.append(f"screen changed during tree capture; retried ({attempt + 1})")
            timings["tree_ms"] = round((time.perf_counter() - t) * 1000, 1)

        if mode in ("vision", "auto"):
            from agent_galaxy import icons

            if icons.icons_available():
                t = time.perf_counter()
                try:
                    vision_els = icons.detect_icons(shot)
                except Exception as exc:
                    notes.append(f"icon detection failed: {exc}")
                timings["icons_ms"] = round((time.perf_counter() - t) * 1000, 1)
            elif mode == "vision":
                raise RuntimeError("icon detection needs extras: install 'agent-galaxy[vision]'")
            else:
                notes.append("icon detection extras not installed; tree only")

        if tree_els and vision_els:
            elements = fuse(tree_els, vision_els, image_height=height)
        elif tree_els:
            elements = renumber(tree_els, height)
        else:
            elements = renumber(vision_els, height)

        som_path = None
        if som:
            from agent_galaxy.som import draw_som_markup

            som_path = draw_som_markup(shot, elements, shot.with_name(f"{shot.stem}_som.png"))

        fg = None
        locked = screen_on = None
        try:
            fg = self.dev.foreground_package()
            locked = self.dev.keyguard_showing()
            screen_on = self.dev.screen_on()
        except Exception:
            pass
        if locked or screen_on is False:
            notes.insert(0, "DEVICE LOCKED or SCREEN OFF: this capture shows the lock/AOD screen, not the app. "
                            "Ask the human to unlock (wait-auth).")

        record = {
            "observation_id": f"obs-{stamp}-{sha[:8]}",
            "serial": self.dev.serial,
            "screenshot_path": str(shot),
            "som_path": som_path,
            "image_sha256": sha,
            "geometry": {"width": width, "height": height},
            "foreground_package": fg,
            "locked": locked,
            "screen_on": screen_on,
            "mode": mode,
            "elements": [e.to_dict() for e in elements],
            "coverage": tree_coverage_gap(tree_els, vision_els) if vision_els else None,
            "timings": {**timings, "total_ms": round((time.perf_counter() - t0) * 1000, 1)},
            "notes": notes,
        }
        self._obs_file.write_text(json.dumps(record, ensure_ascii=False))
        return record

    def last_observation(self) -> Optional[dict[str, Any]]:
        try:
            return json.loads(self._obs_file.read_text())
        except (OSError, ValueError):
            return None

    # --- target resolution ---------------------------------------------
    def resolve(self, target: str) -> tuple[int, int, Optional[str]]:
        """Target forms: '@e4' / 'e4' / '0004' (from last observation), or 'x,y' pixels."""
        raw = str(target).strip()
        if "," in raw:
            xs, ys = raw.split(",", 1)
            return int(float(xs)), int(float(ys)), None
        ref = normalize_ref(raw)
        obs = self.last_observation()
        if not obs:
            raise ControlPolicyError("NO_OBSERVATION", "No observation yet; run observe first.")
        for el in obs["elements"]:
            if el["ref"] == ref:
                return el["center"]["x"], el["center"]["y"], _label_at_tap_point(el, obs["elements"])
        raise ControlPolicyError("UNKNOWN_REF", f"{ref} not in last observation ({obs['observation_id']}).")

    # --- request ids (idempotency) ---------------------------------------
    @property
    def _requests_file(self) -> Path:
        return self.state_dir / "requests.json"

    def _load_requests(self) -> dict[str, Any]:
        try:
            data = json.loads(self._requests_file.read_text())
            return data if isinstance(data, dict) else {}
        except (OSError, ValueError):
            return {}

    def _done_request(self, request_id: Optional[str]) -> Optional[dict[str, Any]]:
        if not request_id:
            return None
        prev = self._load_requests().get(request_id)
        if not prev:
            return None
        return {"ok": True, "skipped": True, "request_id": request_id, "action": prev.get("action"),
                "done_at": prev.get("ts")}

    def _record_request(self, request_id: Optional[str], action: str) -> None:
        """Remember a request id that succeeded, so a retried tool call does not act twice."""
        if not request_id or self.policy.dry_run:
            return
        data = self._load_requests()
        data[request_id] = {"action": action, "serial": self.dev.serial, "ts": datetime.now(timezone.utc).isoformat()}
        if len(data) > MAX_REMEMBERED_REQUESTS:
            data = dict(list(data.items())[-MAX_REMEMBERED_REQUESTS:])
        tmp = self._requests_file.with_suffix(".tmp")
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as fp:
            json.dump(data, fp, ensure_ascii=False)
        os.replace(tmp, self._requests_file)

    # --- actions --------------------------------------------------------
    def _guard_state(self) -> dict[str, Any]:
        """Foreground app, lock and call state; a failed probe never blocks (best effort, like before)."""
        state: dict[str, Any] = {"foreground_package": None, "locked": False, "in_call": False}
        for key, probe in (("foreground_package", "foreground_package"), ("locked", "keyguard_showing"),
                           ("in_call", "in_call")):
            try:
                state[key] = getattr(self.dev, probe)()
            except Exception:
                pass
        return state

    def _gate(self, action: str, params: dict[str, Any], *, confirm_risky: bool = False, label: Optional[str] = None,
              state: Optional[dict[str, Any]] = None) -> bool:
        st = state if state is not None else self._guard_state()
        self.policy.check_target_label_risk(label, confirm_risky=confirm_risky)
        reason = self.policy.check_action(action, params, foreground_package=st["foreground_package"],
                                          keyguard_showing=bool(st["locked"]), in_call=bool(st["in_call"]),
                                          confirm_risky=confirm_risky)
        return reason != "dry_run_allowed"

    def tap(self, target: str, *, confirm_risky: bool = False, long: bool = False, observation_id: Optional[str] = None,
            force: bool = False, request_id: Optional[str] = None) -> dict[str, Any]:
        action = "long_press" if long else "tap"
        done = self._done_request(request_id)
        if done:
            return done
        x, y, label = self.resolve(target)
        st = self._guard_state()
        is_ref = "," not in str(target)
        if is_ref or observation_id:  # refs come from the last observation; bare pixels only when tied to one
            self.policy.check_fresh_observation(action, last=self.last_observation(), observation_id=observation_id,
                                                current_package=st["foreground_package"], force=force)
        if self._gate(action, {"x": x, "y": y, "target": target}, confirm_risky=confirm_risky, label=label, state=st):
            (self.dev.long_press if long else self.dev.tap)(x, y)
        self._record_request(request_id, action)
        return {"ok": True, "action": action, "x": x, "y": y, "label": label, "dry_run": self.policy.dry_run}

    # --- natural-language grounding (UI-Venus) ---------------------------
    def locate(self, instruction: str) -> dict[str, Any]:
        """Find where `instruction` ("검색 버튼", "결제하기") is on the current screen. Read-only."""
        from agent_galaxy.grounding import get_grounder

        self.policy.check_action("locate")
        out_dir = self.state_dir / "captures"
        out_dir.mkdir(parents=True, exist_ok=True)
        shot = out_dir / f"locate-{datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%f')[:-3]}.png"
        shot.write_bytes(self.dev.screencap_png())
        res = get_grounder().locate(shot, instruction)
        if res is None:
            return {"ok": False, "error": "NOT_FOUND", "instruction": instruction, "screenshot_path": str(shot)}
        hit = self._element_at(res.x, res.y)
        return {"ok": True, "instruction": instruction, **res.to_dict(), "element": hit, "screenshot_path": str(shot)}

    def _element_at(self, x: int, y: int) -> Optional[dict[str, Any]]:
        """Smallest element of the last observation containing (x, y) — gives the risk gate a real label."""
        obs = self.last_observation()
        if not obs:
            return None
        best = None
        for el in obs["elements"]:
            b = el["bounds"]
            if b["x"] <= x <= b["x"] + b["width"] and b["y"] <= y <= b["y"] + b["height"]:
                if best is None or b["width"] * b["height"] < best["bounds"]["width"] * best["bounds"]["height"]:
                    best = el
        return {"ref": best["ref"], "label": best["label"], "role": best["role"]} if best else None

    def tap_find(self, instruction: str, *, confirm_risky: bool = False, long: bool = False, force: bool = False,
                 request_id: Optional[str] = None) -> dict[str, Any]:
        """Locate by description, then tap. The instruction text itself also goes through the risk gate.

        Grounding takes about a second; if another app came to the front meanwhile, the point no longer
        means what the model saw, so that is refused as STALE_OBSERVATION like a ref tap (force=True accepts it).
        """
        done = self._done_request(request_id)
        if done:
            return done
        self.policy.check_target_label_risk(instruction, confirm_risky=confirm_risky)
        try:
            fg_seen = self.dev.foreground_package()
        except Exception:
            fg_seen = None
        loc = self.locate(instruction)
        if not loc["ok"]:
            return loc
        action = "long_press" if long else "tap"
        st = self._guard_state()
        self.policy.check_fresh_observation(
            action, last={"observation_id": Path(loc["screenshot_path"]).stem, "foreground_package": fg_seen},
            current_package=st["foreground_package"], force=force)
        # The element label comes from the last observation; trust it only if that was of this app.
        obs = self.last_observation() or {}
        same_app = obs.get("foreground_package") in (None, st["foreground_package"])
        x, y = loc["x"], loc["y"]
        hit_ref = (loc.get("element") or {}).get("ref")
        hit = next((e for e in obs.get("elements", []) if e.get("ref") == hit_ref), None) if same_app else None
        label = _label_at_tap_point(hit, obs["elements"], (x, y)) if hit else None
        if self._gate(action, {"x": x, "y": y, "find": instruction}, confirm_risky=confirm_risky, label=label,
                      state=st):
            (self.dev.long_press if long else self.dev.tap)(x, y)
        self._record_request(request_id, action)
        return {"ok": True, "action": action, "x": x, "y": y, "find": instruction, "element": loc.get("element"),
                "ground_ms": loc["ms"], "dry_run": self.policy.dry_run}

    def swipe(self, direction_or_coords: str, *, duration_ms: int = 350, request_id: Optional[str] = None) -> dict[str, Any]:
        done = self._done_request(request_id)
        if done:
            return done
        w, h = self.dev.screen_size()
        presets = {
            "up": (w // 2, int(h * 0.75), w // 2, int(h * 0.25)),
            "down": (w // 2, int(h * 0.25), w // 2, int(h * 0.75)),
            "left": (int(w * 0.85), h // 2, int(w * 0.15), h // 2),
            "right": (int(w * 0.15), h // 2, int(w * 0.85), h // 2),
        }
        if direction_or_coords in presets:
            x1, y1, x2, y2 = presets[direction_or_coords]
        else:
            x1, y1, x2, y2 = (int(v) for v in direction_or_coords.split(","))
        if self._gate("swipe", {"from": [x1, y1], "to": [x2, y2], "duration_ms": duration_ms}):
            # A swipe across an open soft keyboard becomes keystrokes (observed on Samsung Keyboard:
            # gesture typing filled a search box with ⁵⁶⅚ㅆ…). Hide the keyboard first.
            try:
                if self.dev.keyboard_shown():
                    self.dev.key("back")
                    time.sleep(0.4)
            except Exception:
                pass
            self.dev.swipe(x1, y1, x2, y2, duration_ms)
        self._record_request(request_id, "swipe")
        return {"ok": True, "action": "swipe", "from": [x1, y1], "to": [x2, y2], "dry_run": self.policy.dry_run}

    def type_text(self, text: str, *, target: Optional[str] = None, observation_id: Optional[str] = None,
                  force: bool = False, request_id: Optional[str] = None) -> dict[str, Any]:
        done = self._done_request(request_id)
        if done:
            return done
        if target:
            self.tap(target, observation_id=observation_id, force=force)
            time.sleep(0.3)
        method = None
        if self._gate("type_text", {"text": text}):
            method = self.dev.type_text(text)
        self._record_request(request_id, "type_text")
        return {"ok": True, "action": "type_text", "length": len(text), "method": method, "dry_run": self.policy.dry_run}

    def clear_text(self, *, target: Optional[str] = None, observation_id: Optional[str] = None, force: bool = False,
                   request_id: Optional[str] = None) -> dict[str, Any]:
        """Empty the focused field (or tap `target` first)."""
        done = self._done_request(request_id)
        if done:
            return done
        if target:
            self.tap(target, observation_id=observation_id, force=force)
            time.sleep(0.3)
        method = None
        if self._gate("clear_text", {}):
            method = self.dev.clear_text()
        self._record_request(request_id, "clear_text")
        return {"ok": True, "action": "clear_text", "method": method, "dry_run": self.policy.dry_run}

    def press_key(self, key: str, *, confirm_risky: bool = False, request_id: Optional[str] = None) -> dict[str, Any]:
        done = self._done_request(request_id)
        if done:
            return done
        if self._gate("press_key", {"key": key}, confirm_risky=confirm_risky):
            self.dev.key(key)
        self._record_request(request_id, "press_key")
        return {"ok": True, "action": "press_key", "key": key, "dry_run": self.policy.dry_run}

    def launch(self, package: str, *, confirm_risky: bool = False, clear_task: bool = False,
               request_id: Optional[str] = None) -> dict[str, Any]:
        done = self._done_request(request_id)
        if done:
            return done
        # Gate on the *target* package too, so a banking app cannot be opened then driven.
        st = self._guard_state()
        self.policy.check_action("launch_app", {"package": package}, foreground_package=package,
                                 keyguard_showing=bool(st["locked"]), in_call=bool(st["in_call"]),
                                 confirm_risky=confirm_risky)
        if not self.policy.dry_run:
            self.dev.launch(package, clear_task=clear_task)
        self._record_request(request_id, "launch_app")
        return {"ok": True, "action": "launch_app", "package": package, "clear_task": clear_task,
                "dry_run": self.policy.dry_run}

    def stop(self, package: str, *, request_id: Optional[str] = None) -> dict[str, Any]:
        done = self._done_request(request_id)
        if done:
            return done
        if self._gate("stop_app", {"package": package}):
            self.dev.force_stop(package)
        self._record_request(request_id, "stop_app")
        return {"ok": True, "action": "stop_app", "package": package, "dry_run": self.policy.dry_run}

    # --- waits ----------------------------------------------------------
    def wait_auth(self, *, timeout_s: float = 120.0, poll_s: float = 1.0) -> dict[str, Any]:
        """Block until the human unlocks / finishes biometric or PIN entry. Never types credentials."""
        self.policy.check_action("wait_auth")
        start = time.monotonic()
        while time.monotonic() - start < timeout_s:
            if not self.dev.keyguard_showing():
                return {"ok": True, "unlocked": True, "waited_s": round(time.monotonic() - start, 1)}
            time.sleep(poll_s)
        return {"ok": False, "unlocked": False, "waited_s": timeout_s}

    def wait_stable(self, *, timeout_s: float = 5.0, interval_s: float = 0.4) -> dict[str, Any]:
        """Wait until two consecutive screenshots are byte-identical (animations settled)."""
        self.policy.check_action("wait_stable")
        start = time.monotonic()
        prev = hashlib.sha256(self.dev.screencap_png()).hexdigest()
        while time.monotonic() - start < timeout_s:
            time.sleep(interval_s)
            cur = hashlib.sha256(self.dev.screencap_png()).hexdigest()
            if cur == prev:
                return {"ok": True, "stable": True, "waited_s": round(time.monotonic() - start, 2)}
            prev = cur
        return {"ok": True, "stable": False, "waited_s": timeout_s}

    def status(self) -> dict[str, Any]:
        d = self.dev
        return {
            "serial": d.serial,
            "sdk": d.sdk_int(),
            "screen": d.screen_size(),
            "screen_on": d.screen_on(),
            "locked": d.keyguard_showing(),
            "in_call": d.in_call(),
            "foreground_package": d.foreground_package(),
            "allow_control": self.policy.allow_control,
            "paused": self.policy.pause_state(),
            "guards": self.policy.describe(),
        }

"""Safety policy: read-only by default, explicit control opt-in, human pause/takeover, financial gates.

Adapted from minpeter/agent-iphone-experiments src/agent_iphone/policy.py (MIT, Copyright (c) 2026
agent-iphone contributors): same gate order (read-only -> unknown -> paused -> control disabled ->
auth/lock -> sensitive app -> params -> rate limit) with Android package names and an auth gate.
Pause state is persisted to a file so a human can `agent-galaxy pause` from another terminal.
"""

from __future__ import annotations

import json
import os
import time
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Optional

from agent_galaxy.adb import ALLOWED_KEYS

CONTROL_ENV_VAR = "AGENT_GALAXY_ALLOW_CONTROL"
STRICT_BLOCK_ENV_VAR = "AGENT_GALAXY_STRICT_BLOCK"

MUTATING_ACTIONS = frozenset({
    "tap", "double_tap", "long_press", "swipe", "type_text", "press_key", "launch_app", "stop_app",
})
READ_ONLY_ACTIONS = frozenset({
    "observe", "locate", "screenshot", "devices", "status", "apps", "wait_stable", "wait_auth", "pause", "resume", "doctor",
})

DEFAULT_RISKY_LABEL_KEYWORDS = (
    "즉시결제", "분할결제", "리볼빙", "송금", "이체", "결제하기", "구매하기", "주문하기", "영구 삭제", "카드 해지",
    "계정 삭제", "Transfer", "Send Money", "Pay Now", "Purchase", "Buy now", "Delete Account", "Place order",
)

# Payment / banking / wallet / crypto apps on Android (package prefixes).
DEFAULT_BLOCKED_PACKAGE_PREFIXES = (
    "viva.republica.toss",
    "com.kakaobank",
    "com.kakaopay",
    "com.kbstar",
    "com.kbcard",
    "com.shinhan",
    "com.wooribank",
    "com.wooricard",
    "com.hanabank",
    "com.kebhana",
    "nh.smart",
    "com.nh.",
    "com.ibk",
    "com.epost.psf",
    "kvp.jjy.MispAndroid320",
    "com.samsung.android.spay",
    "com.samsung.android.samsungpay",
    "com.google.android.apps.walletnfcrel",
    "com.paypal",
    "com.squareup.cash",
    "com.venmo",
    "com.coinbase",
    "com.binance",
    "com.dunamu.exchange",
    "com.btckorea",
)

AUTH_PACKAGE_HINTS = (
    "com.android.systemui",  # keyguard / biometric prompt overlay
)


class ControlPolicyError(PermissionError):
    def __init__(self, code: str, message: str, details: Optional[dict[str, Any]] = None) -> None:
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details or {}

    def to_dict(self) -> dict[str, Any]:
        return {"error": self.code, "message": self.message, "details": self.details}


def _truthy(name: str) -> bool:
    return os.environ.get(name, "").strip().lower() in ("1", "true", "yes", "on")


@dataclass
class ControlPolicy:
    allow_control: bool = False
    dry_run: bool = False
    require_approval_for_risky: bool = True
    strict_block: bool = False
    max_text_length: int = 500
    min_action_interval_ms: float = 50.0
    blocked_package_prefixes: tuple[str, ...] = DEFAULT_BLOCKED_PACKAGE_PREFIXES
    risky_label_keywords: tuple[str, ...] = DEFAULT_RISKY_LABEL_KEYWORDS
    state_dir: Optional[Path] = None
    _last_action_ts: float = field(default=0.0, init=False, repr=False)

    @classmethod
    def from_flags(cls, *, allow_control: bool = False, dry_run: bool = False, state_dir: Optional[Path] = None) -> "ControlPolicy":
        return cls(
            allow_control=bool(allow_control or _truthy(CONTROL_ENV_VAR)),
            dry_run=dry_run,
            strict_block=_truthy(STRICT_BLOCK_ENV_VAR),
            state_dir=state_dir,
        )

    # --- pause / takeover (file-backed so another process can flip it) ---
    @property
    def _pause_file(self) -> Optional[Path]:
        return self.state_dir / "paused.json" if self.state_dir else None

    def pause_state(self) -> dict[str, Any]:
        pf = self._pause_file
        if pf and pf.is_file():
            try:
                return json.loads(pf.read_text())
            except (OSError, ValueError):
                return {"paused": True, "reason": "unreadable pause file"}
        return {"paused": False}

    def set_paused(self, paused: bool, reason: Optional[str] = None) -> None:
        pf = self._pause_file
        if pf is None:
            raise ControlPolicyError("NO_STATE_DIR", "pause requires a state directory")
        if paused:
            pf.parent.mkdir(parents=True, exist_ok=True)
            pf.write_text(json.dumps({"paused": True, "reason": reason, "since": datetime.now(timezone.utc).isoformat()}))
        else:
            pf.unlink(missing_ok=True)

    # --- gates ----------------------------------------------------------
    def check_target_label_risk(self, label: Optional[str], *, confirm_risky: bool = False) -> None:
        if not self.require_approval_for_risky or confirm_risky or not label:
            return
        low = label.lower()
        for kw in self.risky_label_keywords:
            if kw.lower() in low:
                self._deny("APPROVAL_REQUIRED", f"Target {label!r} matched high-risk keyword {kw!r}. "
                           "Re-run with --confirm-risky only after explicit owner approval.",
                           {"target_label": label, "matched_keyword": kw}, "risk_gate")

    def check_action(
        self,
        action: str,
        params: Optional[dict[str, Any]] = None,
        *,
        foreground_package: Optional[str] = None,
        keyguard_showing: bool = False,
        confirm_risky: bool = False,
    ) -> str:
        params = params or {}
        if action in READ_ONLY_ACTIONS:
            self._audit(action, params, True, "read_only_allowed")
            return "read_only_allowed"
        if action not in MUTATING_ACTIONS:
            self._deny("UNKNOWN_ACTION", f"Unsupported action {action!r}", {"allowed": sorted(MUTATING_ACTIONS)}, action)
        ps = self.pause_state()
        if ps.get("paused"):
            self._deny("PAUSED_BY_HUMAN", f"Control paused for human takeover ({ps.get('reason') or 'no reason'}). "
                       "Run `agent-galaxy resume` to continue.", ps, action)
        if not self.allow_control:
            self._deny("CONTROL_DISABLED", f"{action!r} blocked: read-only mode. Pass --allow-control or set "
                       f"{CONTROL_ENV_VAR}=1 to authorize device control.", {"action": action}, action)
        if keyguard_showing and action not in ("press_key",):
            self._deny("AUTH_REQUIRED", "Device is locked / showing an auth prompt. Hand off to the human "
                       "(`agent-galaxy wait-auth`) instead of entering PIN or biometrics.", {}, action)
        if foreground_package and (self.strict_block or not confirm_risky):
            low = foreground_package.lower()
            for prefix in self.blocked_package_prefixes:
                if low.startswith(prefix.lower()):
                    how = ("strict block active; cannot override" if self.strict_block
                           else "re-run with --confirm-risky only after explicit owner approval")
                    self._deny("BLOCKED_SENSITIVE_APP", f"Refusing to automate sensitive/financial app "
                               f"{foreground_package!r} ({how}).",
                               {"foreground_package": foreground_package, "matched_prefix": prefix}, action)
        self._validate(action, params)
        now = time.monotonic()
        if self.min_action_interval_ms > 0 and self._last_action_ts > 0:
            elapsed = (now - self._last_action_ts) * 1000.0
            if elapsed < self.min_action_interval_ms:
                self._deny("RATE_LIMITED", f"Actions too fast ({elapsed:.1f}ms).", {"elapsed_ms": round(elapsed, 1)}, action)
        self._last_action_ts = now
        reason = "dry_run_allowed" if self.dry_run else "control_explicitly_enabled"
        self._audit(action, params, True, reason)
        return reason

    def _validate(self, action: str, params: dict[str, Any]) -> None:
        if action == "type_text":
            text = params.get("text")
            if not isinstance(text, str) or not text:
                self._deny("INVALID_PARAMS", "type_text requires non-empty text", {}, action)
            if len(text) > self.max_text_length:
                self._deny("TEXT_TOO_LONG", f"text length {len(text)} > {self.max_text_length}", {}, action)
        elif action == "press_key":
            if str(params.get("key", "")).lower() not in ALLOWED_KEYS:
                self._deny("INVALID_KEY", f"unsupported key {params.get('key')!r}", {"allowed": sorted(ALLOWED_KEYS)}, action)
            if str(params.get("key", "")).lower() == "power":
                self._deny("INVALID_KEY", "power key is reserved for the human", {}, action)
        elif action == "swipe":
            d = int(params.get("duration_ms", 350))
            if not 10 <= d <= 5000:
                self._deny("INVALID_PARAMS", f"duration_ms must be 10..5000, got {d}", {}, action)
        elif action in ("launch_app", "stop_app"):
            if not str(params.get("package", "")).strip():
                self._deny("INVALID_PARAMS", f"{action} requires a package", {}, action)

    # --- audit ----------------------------------------------------------
    def _deny(self, code: str, msg: str, details: dict[str, Any], action: str) -> None:
        self._audit(action, details, False, code)
        raise ControlPolicyError(code, msg, details)

    def _audit(self, action: str, params: dict[str, Any], allowed: bool, reason: str) -> None:
        if self.state_dir is None:
            return
        safe = dict(params)
        if isinstance(safe.get("text"), str):
            safe["text"] = f"<redacted len={len(safe['text'])}>"
        line = json.dumps({"ts": datetime.now(timezone.utc).isoformat(), "action": action, "allowed": allowed,
                           "reason": reason, "dry_run": self.dry_run, "params": safe}, ensure_ascii=False)
        try:
            self.state_dir.mkdir(parents=True, exist_ok=True)
            fd = os.open(self.state_dir / "audit.jsonl", os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
            with os.fdopen(fd, "a") as fp:
                fp.write(line + "\n")
        except OSError:
            pass

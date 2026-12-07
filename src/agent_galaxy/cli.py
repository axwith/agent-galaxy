"""agent-galaxy CLI."""

from __future__ import annotations

import argparse
import json
import sys
from typing import Any

from agent_galaxy import __version__
from agent_galaxy.adb import AdbError, list_devices
from agent_galaxy.policy import ControlPolicyError
from agent_galaxy.service import AndroidSession


def _print(obj: Any, as_json: bool) -> None:
    if as_json:
        print(json.dumps(obj, ensure_ascii=False, indent=2))
        return
    if isinstance(obj, dict) and "elements" in obj:
        print(f"{obj['observation_id']}  {obj['geometry']['width']}x{obj['geometry']['height']}  "
              f"fg={obj.get('foreground_package')}  {obj['timings']}")
        print(f"screenshot: {obj['screenshot_path']}")
        if obj.get("som_path"):
            print(f"som:        {obj['som_path']}")
        if obj.get("coverage"):
            print(f"coverage:   {obj['coverage']}")
        for n in obj.get("notes", []):
            print(f"note: {n}")
        for el in obj["elements"]:
            num = int(el["ref"][2:])
            flags = ",".join(k for k, v in (el.get("attrs") or {}).items() if v is True)
            ident = f" #{el['identifier'].split('/')[-1]}" if el.get("identifier") else ""
            print(f"  {num:04d} {el['ref']:<6} {el['role']:<8} {el['label'][:48]!r}{ident} "
                  f"@{el['center']['x']},{el['center']['y']} [{el['source']}]{' ' + flags if flags else ''}")
        return
    print(json.dumps(obj, ensure_ascii=False))


def _add_freshness(sp: argparse.ArgumentParser) -> None:
    sp.add_argument("--observation-id", help="refuse if this is not the latest observation (STALE_OBSERVATION)")
    sp.add_argument("--force", action="store_true", help="act even though the foreground app changed since observe")


def _add_request_id(sp: argparse.ArgumentParser) -> None:
    sp.add_argument("--request-id", help="idempotency key: a request id that already succeeded is skipped")


def _print_status(st: dict) -> None:
    g = st.get("guards") or {}
    on = [name for name in ("read_only", "dry_run", "paused", "strict_block") if g.get(name)]
    print(f"{st['serial']}  sdk={st['sdk']}  screen={st['screen'][0]}x{st['screen'][1]}  fg={st['foreground_package']}")
    print(f"state:  screen_on={st['screen_on']}  locked={st['locked']}  in_call={st['in_call']}")
    print(f"mode:   {', '.join(on) if on else 'control enabled'}")
    print("guards: locked->AUTH_REQUIRED  in_call->IN_CALL  risky label / messenger Enter->APPROVAL_REQUIRED  "
          f"stale observation->STALE_OBSERVATION  sensitive apps={g.get('blocked_package_prefixes')}")
    if st.get("paused", {}).get("paused"):
        print(f"paused: {st['paused'].get('reason')} (since {st['paused'].get('since')}); human runs `agent-galaxy resume`")


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(prog="agent-galaxy", description="Let AI agents read and control a real Android phone over ADB.")
    p.add_argument("--version", action="version", version=__version__)
    p.add_argument("-s", "--serial", help="device serial (default: the only connected device or $ANDROID_SERIAL)")
    p.add_argument("--allow-control", action="store_true", help="authorize mutating actions (default read-only)")
    p.add_argument("--dry-run", action="store_true", help="run policy checks but do not touch the device")
    p.add_argument("--json", action="store_true", help="JSON output")
    sub = p.add_subparsers(dest="cmd", required=True)
    _orig_add = sub.add_parser

    def _add(name, **kw):
        sp = _orig_add(name, **kw)
        sp.add_argument("--json", action="store_true", default=argparse.SUPPRESS, help="JSON output")
        return sp

    sub.add_parser = _add  # type: ignore[method-assign]

    sub.add_parser("devices", help="list connected devices")
    sub.add_parser("connect", help="reconnect paired Wi-Fi phones via mDNS")
    sub.add_parser("status", help="device + policy status")
    o = sub.add_parser("observe", help="screenshot + numbered UI elements")
    o.add_argument("--mode", choices=["auto", "tree", "vision", "none"], default="auto")
    o.add_argument("--som", action="store_true", help="also write a Set-of-Mark annotated PNG")
    o.add_argument("--out-dir")
    lo = sub.add_parser("locate", help='find a described element with UI-Venus: locate "검색 버튼"')
    lo.add_argument("instruction")
    t = sub.add_parser("tap", help='tap @eN / 000N / x,y, or --find "설명" (UI-Venus)')
    t.add_argument("target", nargs="?")
    t.add_argument("--find", help="natural-language description of what to tap")
    t.add_argument("--long", action="store_true")
    t.add_argument("--confirm-risky", action="store_true")
    _add_freshness(t)
    _add_request_id(t)
    t.add_argument("--observe-after", action="store_true")
    t.add_argument("--som", action="store_true")
    sw = sub.add_parser("swipe", help="swipe up|down|left|right or x1,y1,x2,y2")
    sw.add_argument("spec")
    sw.add_argument("--duration-ms", type=int, default=350)
    _add_request_id(sw)
    ty = sub.add_parser("type", help="type text (Unicode needs the IME helper)")
    ty.add_argument("text")
    ty.add_argument("--into", help="tap this target first")
    _add_freshness(ty)
    _add_request_id(ty)
    cl = sub.add_parser("clear", help="empty the focused text field")
    cl.add_argument("--into", help="tap this target first")
    _add_freshness(cl)
    _add_request_id(cl)
    k = sub.add_parser("key", help="press a key: back, home, enter, recents, ...")
    k.add_argument("name")
    k.add_argument("--confirm-risky", action="store_true", help="allow Enter in a messenger (may send)")
    _add_request_id(k)
    la = sub.add_parser("launch", help="launch an app by package")
    la.add_argument("package")
    la.add_argument("--confirm-risky", action="store_true")
    la.add_argument("--clear-task", action="store_true", help="force-stop first and open on the app's first screen")
    _add_request_id(la)
    st = sub.add_parser("stop", help="force-stop an app")
    st.add_argument("package")
    _add_request_id(st)
    sub.add_parser("apps", help="list third-party packages")
    pa = sub.add_parser("pause", help="human takeover: block all agent control")
    pa.add_argument("reason", nargs="?")
    sub.add_parser("resume", help="end human takeover")
    wa = sub.add_parser("wait-auth", help="wait for the human to unlock / finish auth")
    wa.add_argument("--timeout", type=float, default=120.0)
    ws = sub.add_parser("wait-stable", help="wait until the screen stops changing")
    ws.add_argument("--timeout", type=float, default=5.0)
    si = sub.add_parser("setup-ime", help="install + verify the Unicode IME helper APK")
    si.add_argument("--apk", required=True)
    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        if args.cmd == "connect":
            from agent_galaxy.adb import connect_paired_devices

            _print({"connected": connect_paired_devices(), "devices": [d.to_dict() for d in list_devices()]}, True)
            return 0
        if args.cmd == "devices":
            _print([d.to_dict() for d in list_devices()], True)
            return 0
        s = AndroidSession(args.serial, allow_control=args.allow_control, dry_run=args.dry_run)
        if args.cmd == "status":
            res: Any = s.status()
            if not args.json:
                _print_status(res)
                return 0
        elif args.cmd == "observe":
            res = s.observe(mode=args.mode, som=args.som, out_dir=args.out_dir)
        elif args.cmd == "locate":
            res = s.locate(args.instruction)
        elif args.cmd == "tap":
            if args.find:
                res = s.tap_find(args.find, confirm_risky=args.confirm_risky, long=args.long, force=args.force,
                                 request_id=args.request_id)
            elif args.target:
                res = s.tap(args.target, confirm_risky=args.confirm_risky, long=args.long,
                            observation_id=args.observation_id, force=args.force, request_id=args.request_id)
            else:
                raise ValueError('tap needs a target (@e4 / 0004 / x,y) or --find "설명"')
            if args.observe_after and not res.get("skipped"):
                s.wait_stable(timeout_s=3.0)
                res = s.observe(som=args.som)
        elif args.cmd == "swipe":
            res = s.swipe(args.spec, duration_ms=args.duration_ms, request_id=args.request_id)
        elif args.cmd == "type":
            res = s.type_text(args.text, target=args.into, observation_id=args.observation_id, force=args.force,
                              request_id=args.request_id)
        elif args.cmd == "clear":
            res = s.clear_text(target=args.into, observation_id=args.observation_id, force=args.force,
                               request_id=args.request_id)
        elif args.cmd == "key":
            res = s.press_key(args.name, confirm_risky=args.confirm_risky, request_id=args.request_id)
        elif args.cmd == "launch":
            res = s.launch(args.package, confirm_risky=args.confirm_risky, clear_task=args.clear_task,
                           request_id=args.request_id)
        elif args.cmd == "stop":
            res = s.stop(args.package, request_id=args.request_id)
        elif args.cmd == "apps":
            res = s.dev.list_packages()
        elif args.cmd == "pause":
            s.policy.set_paused(True, args.reason)
            res = s.policy.pause_state()
        elif args.cmd == "resume":
            s.policy.set_paused(False)
            res = s.policy.pause_state()
        elif args.cmd == "wait-auth":
            res = s.wait_auth(timeout_s=args.timeout)
        elif args.cmd == "wait-stable":
            res = s.wait_stable(timeout_s=args.timeout)
        elif args.cmd == "setup-ime":
            s.dev.install_apk(args.apk)
            from agent_galaxy.adb import IME_HELPER_PACKAGE, IME_HELPER_SERVICE

            ok = s.dev.package_installed(IME_HELPER_PACKAGE)
            s.dev.shell(f"ime enable {IME_HELPER_SERVICE}")
            res = {"ok": ok, "package": IME_HELPER_PACKAGE}
        else:
            raise SystemExit(2)
        _print(res, args.json)
        return 0
    except ControlPolicyError as exc:
        print(json.dumps(exc.to_dict(), ensure_ascii=False), file=sys.stderr)
        return 3
    except (AdbError, RuntimeError, ValueError) as exc:
        print(json.dumps({"error": type(exc).__name__, "message": str(exc)}, ensure_ascii=False), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

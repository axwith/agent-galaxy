# agent-galaxy-experiments

> **PRIVATE EXPERIMENTAL DOGFOODING REPO**
> This repository (`minpeter/agent-galaxy-experiments`) is **permanently private** for active development, real-device dogfooding, and protocol experimentation for `agent-galaxy` — a Linux-native (plus macOS/Windows) CLI & MCP server for observing and controlling physical Android phones over USB or Wireless ADB.
> Public releases will be synced cleanly to `minpeter/agent-galaxy` / PyPI in Milestone M4. **Never change this repository's visibility to public.**

`agent-galaxy` is the Android sibling to [`agent-iphone`](https://github.com/minpeter/agent-iphone), designed for **CLI, MCP, safety-guard, and outcome-contract parity** so AI agents (Claude Code, Codex, Cursor, Antigravity, shell workflows) can drive physical iOS and Android devices through the same ergonomic mental model.

## Pure Rust Workspace (RIIR)

The current implementation is a pure-Rust five-crate workspace. The original Python implementation remains in `src/agent_galaxy` as a compatibility reference; new development and release verification use Rust.

| Crate | Responsibility |
| --- | --- |
| `agent-galaxy-protocol` | ADB/TCP-5037, dumpsys, raw screencap, UIAutomator AX, embedded MIT helper DEX, scrcpy wire protocol, logcat, recording |
| `agent-galaxy-vision` | Tesseract/macOS Vision/optional ONNX OCR, hybrid fusion, Cobalt SoM, grids, coordinate transforms, diffs |
| `agent-galaxy-core` | `AndroidClient`, selectors, safety policy, control locks, daemon IPC, QuickJS scripting |
| `agent-galaxy-mcp` | JSON-RPC 2.0 stdio/loopback HTTP MCP server, 25 tools, four schema profiles |
| `agent-galaxy` | `cargo install` package producing `agent-galaxy` and `agent-galaxy-mcp` |

```bash
# Install both binaries from crates.io
cargo install agent-galaxy

# Read-only by default
agent-galaxy doctor --device
agent-galaxy devices
agent-galaxy status --human --lang ko
agent-galaxy observe --som --grid

# Explicitly scoped control; never enter financial apps
agent-galaxy --allow-control --strict-block \
  --lock-package com.android.settings launch com.android.settings

# MCP (25 android_* tools; resume is deliberately terminal-only)
agent-galaxy-mcp
```

Local verification:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p agent-galaxy
```

---

## Target Architecture

```mermaid
flowchart LR
    Agent["AI Agent (Claude Code / Codex / Cursor / CLI)"]
    Surface["agent-galaxy CLI & agent-galaxy-mcp"]
    Daemon["Persistent Daemon (0600 Unix Socket + Control Lock + Keep-Awake)"]
    Transport["USB / Wireless ADB + scrcpy-server + UIAutomator2/AX Bridge"]
    Device["Physical Android Device (No Root Required)"]

    Agent --> Surface --> Daemon --> Transport --> Device
    Device -. "scrcpy/screencap PNG + AX XML/JSON + logcat + foreground pkg" .-> Transport
```

### Core Pillars

1. **USB & Wireless ADB (No Root)**
   - First-class support for USB ADB (`adb devices -l`) and Android 11+ Wireless Debugging (`adb pair` / mDNS discovery / `adb connect <ip>:<port>`), plus legacy `adb tcpip 5555` fallback.
   - Multi-device isolation via `--serial` / `AGENT_GALAXY_SERIAL` and per-device runtime dirs.
2. **Fast Screen Capture (`scrcpy` + `screencap` Fallback)**
   - Persistent `scrcpy-server` (`v5.0.1`, `Apache-2.0`) video stream decoded via host `ffmpeg` pipe for sub-50ms frame grabs, `wait-stable`, and low-overhead screen recording (`record`).
   - Zero-setup M1 fallback to USB raw RGBA `adb exec-out screencap` (~50–100ms, 16B/12B header auto-detect) and Wireless `-p` PNG when `scrcpy` is unavailable — never writing screenshots to `/sdcard/`.
3. **UIAutomator / Accessibility Tree Dump**
   - Native Android UI hierarchy (`read` / `find` / `ax`) via zero-install persistent `app_process` helper DEX (`uiautomator2` v3 pattern: `waitForIdleTimeout=0`, `FLAG_DONT_SUPPRESS_ACCESSIBILITY_SERVICES`, API 34+ `clearCache()`, Compose `testTag`) with `uiautomator dump /dev/tty` fallback.
   - Exposes exact pixel bounds, `resource-id`, `content-desc`, `text`, `class`, `package`, and state flags (`clickable`, `enabled`, `focused`, `selected`, `checked`), plus explicit `FLAG_SECURE` detection.
4. **Vision `--som` (Hybrid AX + RapidOCR + MIT OmniParser ONNX)**
   - Optional `[vision]` extra combining `RapidOCR` (`rapidocr>=3.10`, `Apache-2.0`) with Korean + English `PP-OCRv5` ONNX and **MIT `OmniParser-v2.0` `icon_detect_v3` (YOLOv9-E ONNX, SHA-256 pinned)** icon detection, fused with Android Accessibility nodes (IoU `>= 0.45`).
   - Renders `#3A5CFF` Electric Cobalt Set-of-Mark (`0001..00NN`) badges aligned 1:1 with `@e1..@eN` refs for WebViews, games, Canvas apps, and unlabeled icons.
5. **IME-Safe Unicode & Korean Text Input**
   - Standard `adb shell input text` and `scrcpy` `INJECT_TEXT` drop non-ASCII / Hangul characters, and stock Android 14–16 has no `adb shell cmd clipboard`.
   - Planned multi-tier Korean-safe pipeline (zero-APK by default; fails closed with `UNICODE_INPUT_UNAVAILABLE` rather than lossy ASCII fallback): (a) zero-APK `scrcpy-server` `SET_CLIPBOARD(paste=true)` / `app_process` `FakeContext` `ClipboardManager` save/restore with focused-node read-back verification, (b) zero-APK Accessibility `ACTION_SET_TEXT` with mandatory read-back verification for paste-blocked native fields, and (c) strict opt-in clean-room MIT headless IME (never bundled or installed by default).
6. **Real-Device Safety Guards (Fail-Closed by Default)**
   - **Read-only by default**: mutating commands fail closed (`CONTROL_DISABLED`, exit code `3`) unless explicitly authorized with `--allow-control` or `AGENT_GALAXY_ALLOW_CONTROL=1`.
   - **Client-side MCP read-only enforcement**: an MCP server started without `--allow-control` rejects mutating tool calls locally even when proxying to a control-enabled daemon.
   - **Human-only `resume`**: agents can call `pause` for emergency human takeover, but `resume` is intentionally omitted from MCP (`OPERATOR_ONLY`) and only runnable from a local terminal.
   - **`wait-auth`**: detects Pixel AOSP & Samsung One UI BiometricPrompt / Keyguard / PIN / Pattern / `FLAG_SECURE` auth screens and blocks until human auth completes and the screen settles.
   - **`call-guard` & `banner-guard`**: aborts cleanly on incoming cellular or VoIP calls (multi-SIM `dumpsys telephony.registry` + `dumpsys telecom` + visual check) and detects/dismisses floating heads-up notifications before top-of-screen taps.
   - **Foreground financial/sensitive-app gate & scope guards**: unlike iOS CoreDevice, Android can verify the active foreground package (`dumpsys activity` / `dumpsys window`) before *every* mutating action, making `AGENT_GALAXY_STRICT_BLOCK=1` a true hard gate for banking, wallet, payment, crypto, and identity apps — complemented by a URI/deep-link scheme gate and optional `--lock-package <pkg>` fail-closed scope.
   - **Honest outcome contract**: every device command returns `outcome: "done" | "not_sent" | "unknown"` (exit codes `0`, `1`, `2`, `3` policy, `4` timeout) — never auto-retrying `unknown`.
7. **CLI + MCP Parity**
   - JSON-first CLI (`agent-galaxy`, with `--human` / `--lang ko|en` formatting) and zero-dependency JSON-RPC 2.0 MCP server (`agent-galaxy-mcp`, stdio + hardened loopback HTTP `/mcp`), mirroring `agent-iphone`'s command and tool schemas.

---

## Documentation

- [docs/architecture.md](docs/architecture.md) — Detailed `agent-iphone` → `agent-galaxy` implementation mapping table, Android technical design notes, and Milestone M1–M4 plan.
- [docs/references.md](docs/references.md) — Verified open-source reference survey (CLI/MCP prior art, `scrcpy`/ADB transport, Accessibility/Korean IME, Vision/SoM license audit, safety gap analysis, and M1–M4 stack decisions).
- [AGENTS.md](AGENTS.md) — Development rules, personal-device safety boundaries, and testing conventions for AI agents and contributors.
- [SECURITY.md](SECURITY.md) — Threat model, fail-closed guarantees, and private runtime/MCP security controls.
- [SKILL.md](SKILL.md) — Agent operational playbook for driving Android devices safely via CLI or MCP.
- [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) — MIT / Apache-2.0 dependency and prior-art license audit.
- [llms.txt](llms.txt) & [server.json](server.json) — Machine-readable CLI/MCP index and MCP registry descriptor.

---

## Legacy Python Reference (Compatibility Only)

The Python implementation is retained so existing fixtures and dogfooding scripts remain reproducible. It is no longer the primary distribution path.

### Prerequisites

- Rust stable (Rust 1.88+ for this lockfile) for the active implementation
- Optional for the legacy reference: Python `>= 3.11` and [`uv`](https://docs.astral.sh/uv/)
- Android Platform Tools (`adb`) on `PATH` for real-device testing
- Optional: `scrcpy` + `ffmpeg`, `tesseract` (`eng`, `kor` fallback OCR)

### Legacy Install & Smoke Test

```bash
uv venv --python 3.12
uv pip install -e ".[dev]"
.venv/bin/pytest -q
```

### Legacy CLI & MCP Usage Examples (M1–M3)

```bash
# Read-only inspection (safe by default; zero device mutation)
.venv/bin/agent-galaxy doctor --device
.venv/bin/agent-galaxy devices --mdns
.venv/bin/agent-galaxy status --human --lang ko
.venv/bin/agent-galaxy observe --som --grid --wait-stable
.venv/bin/agent-galaxy read --app --interactive
.venv/bin/agent-galaxy find 'role=toggle checked=true' --unique

# Deterministic offline mock mode (no device required)
.venv/bin/agent-galaxy observe --mock --som
.venv/bin/agent-galaxy status --mock --human --lang en

# Fail-closed safety verification (exits with code 3 / CONTROL_DISABLED)
.venv/bin/agent-galaxy tap 100 200

# Explicitly authorized control (--allow-control) + IME-safe Korean typing
.venv/bin/agent-galaxy --allow-control launch com.android.settings --kill-existing
.venv/bin/agent-galaxy --allow-control tap 'label~="Search"'
.venv/bin/agent-galaxy --allow-control type "안녕하세요 한글 입력 🚀" --clear --verify
.venv/bin/agent-galaxy --allow-control scroll down --until 'label~="System"'

# Resident 0600 Unix-socket daemon (enables warm 0.24s helper DEX AX + record + logcat)
.venv/bin/agent-galaxy daemon start
.venv/bin/agent-galaxy record start --max-seconds 30
.venv/bin/agent-galaxy record stop
.venv/bin/agent-galaxy logcat start
.venv/bin/agent-galaxy logcat read --after 0 --max 50
.venv/bin/agent-galaxy pause --reason "manual login"
.venv/bin/agent-galaxy resume   # operator local terminal ONLY (never exposed over MCP)

# Zero-dependency MCP server (24 android_* tools; read-only by default)
.venv/bin/agent-galaxy-mcp
.venv/bin/agent-galaxy-mcp --tool-prefix phone_ --tools status,observe,read,find
.venv/bin/agent-galaxy-mcp --http --host 127.0.0.1 --port 8765
```

### Key Environment Variables

| Variable | Description |
| --- | --- |
| `AGENT_GALAXY_ALLOW_CONTROL=1` | Explicitly enable mutating input/app actions (read-only by default) |
| `AGENT_GALAXY_STRICT_BLOCK=1` | Hard-block financial/banking/wallet/crypto packages without `confirm_risky` override |
| `AGENT_GALAXY_SERIAL` | Target Android device serial or `host:port` (equivalent to `AGENT_IPHONE_UDID`) |
| `AGENT_GALAXY_RUNTIME_DIR` | Private `0700` runtime directory override (default `$XDG_RUNTIME_DIR/agent-galaxy`) |
| `AGENT_GALAXY_SOCKET` | Daemon Unix domain socket path override (`0600`) |
| `AGENT_GALAXY_SESSION` | Per-worker private session key for `control_lock` coordination |
| `AGENT_GALAXY_MODEL_DIR` | Cache directory for RapidOCR / OmniParser ONNX models |

---

## Milestones Overview

| Milestone | Scope | Status |
| --- | --- | --- |
| **M0** | Private repo scaffold, architecture blueprint, safety rules, CLI skeleton & smoke tests | Complete |
| **M1** | Read-only core: `devices`, `doctor [--device]`, `status`, `apps`, `observe`/`snapshot`/`screenshot`, `read`/`find`/`ax`, `pull`, `ControlPolicy` gates, `--mock` | Complete |
| **M2** | Input & IME-safe Korean typing: `act`/`tap`/`swipe`/`drag`/`scroll --until`/`pinch`/`type`/`fill`/`key`/`button`/`rotate`/`launch`/`terminate`/`push`, `scrcpy` v5.0.1 + `ffmpeg` bridge, clean-room MIT zero-APK `app_process` helper DEX, `batch`/`wait`, `0600` Unix-socket daemon + `control_lock`, `pair-wifi`/`connect`/`config` | Complete |
| **M3** | Hybrid AX + Vision `--som` (`#3A5CFF` Cobalt badges, RapidOCR + MIT OmniParser ONNX + Tesseract fallback), full safety guards (`wait-auth`/`pause`/operator-only `resume`/`call-guard`/`banner-guard`/`wait-stable`/financial gate/`--lock-package`/URI gate), zero-dependency 24-tool `agent-galaxy-mcp` (stdio + hardened loopback HTTP `/mcp`), `record`/`logcat`/`dnd`/`diagnose`, `--human --lang ko\|en` | Complete |
| **M4** | CI matrix (`.github/workflows/ci.yml`), `SECURITY.md`/`SKILL.md`/`THIRD_PARTY_NOTICES`/`llms.txt`/`server.json`, Android 15 live QA & regression tests (**Readiness Complete**; public `minpeter/agent-galaxy` sync & PyPI publish deferred until explicit approval) | Readiness Complete |
| **M5** | Pure-Rust five-crate RIIR, embedded helper-DEX parity, 25-tool MCP schemas, 3-OS Rust CI, Samsung Android 9 real-device QA, and crates.io packaging | Implemented |

---

## Acknowledgements & Prior Art

`agent-galaxy` builds clean-room MIT code informed by design patterns from the open-source Android and mobile-agent ecosystem (full license audit in [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) and [docs/references.md](docs/references.md)):

- **[`Genymobile/scrcpy`](https://github.com/Genymobile/scrcpy)** (`Apache-2.0`) — low-latency H.264/H.265/AV1 display streaming, multi-touch HID control, and clipboard wire protocol design.
- **[`openatx/uiautomator2`](https://github.com/openatx/uiautomator2)** (`MIT`) — zero-APK `app_process` `UiAutomation` helper architecture (`waitForIdleTimeout=0`, TalkBack-safe flags, API 34+ cache clearing).
- **[`RapidAI/RapidOCR`](https://github.com/RapidAI/RapidOCR)** (`Apache-2.0`) & **[`microsoft/OmniParser`](https://github.com/microsoft/OmniParser)** (`MIT` `icon_detect_v3` ONNX) — permissive-license hybrid Vision/OCR & Set-of-Mark perception.
- **[`minpeter/agent-iphone`](https://github.com/minpeter/agent-iphone)** (`MIT`) — CLI, 24-tool MCP schema, honest outcome contract, and real-device fail-closed safety guard architecture.

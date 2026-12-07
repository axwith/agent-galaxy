# Third-party notices

## crates/ (Rust implementation)

The five crates under `crates/` are derived from `agent-android` 0.1.0 by minpeter
(crates.io: agent-android, agent-android-core, agent-android-protocol, agent-android-vision,
agent-android-mcp; repository https://github.com/minpeter/agent-android), published under the MIT License.
They were renamed to `agent-galaxy-*` and modified (UI-Venus grounding, real-device fixes, new commands);
see the git history from commit 93a7b94.

The embedded `agent-android-helper.dex` is part of that distribution (MIT). The optional `scrcpy-server`
(Apache-2.0) is not bundled; it is used only if installed on the host.

MIT License

Copyright (c) 2026 agent-android contributors

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and
to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO
THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

## Grounding model (downloaded at runtime, not bundled)

`mlx-community/UI-Venus-1.5-2B-6bit` (from inclusionAI/UI-Venus-1.5-2B) is fetched by `agent-galaxy grounding serve`
under its own license; check it before redistributing model files.

## legacy-python/ (previous Python implementation, kept for reference)

- `legacy-python/src/agent_galaxy/som.py` and parts of `policy.py`/`elements.py` are ported from
  minpeter/agent-iphone-experiments (MIT, Copyright (c) 2026 agent-iphone contributors), a private collaboration:
  do not publish this project without the owner's permission.
- The optional Android IME helper APK and its adb contract come from callstack/agent-device
  (MIT, Copyright (c) 2026 Callstack).
- OmniParser icon_detect ONNX weights are downloaded at runtime (AGPL-3.0 — check before redistribution).

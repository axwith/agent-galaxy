# Third-party notices

- `src/agent_android/vision.py` is ported from minpeter/agent-iphone-experiments
  `src/agent_iphone/vision.py`; `policy.py` and `elements.py` adapt the same project's policy/ocr models.
  MIT License, Copyright (c) 2026 agent-iphone contributors. That repository is a private collaboration:
  do not publish this project without the owner's permission.
- The optional Android helper APKs (snapshot helper, IME helper) and their adb invocation contract come from
  callstack/agent-device (MIT License, Copyright (c) 2026 Callstack).
- OmniParser icon_detect ONNX weights and PaddleOCR Korean recognizer are downloaded at runtime from Hugging Face
  under their own licenses (OmniParser icon_detect: AGPL-3.0 — check before redistribution).

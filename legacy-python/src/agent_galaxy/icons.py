"""OmniParser icon_detect (YOLO, ONNX) — finds clickable boxes the accessibility tree misses.

No OCR: boxes come back unlabeled ("ICON"). Natural-language targeting is handled by grounding.py
(UI-Venus), which reads the screen itself.
"""

from __future__ import annotations

import logging
import os
import tempfile
import threading
import urllib.request
from pathlib import Path
from typing import Any, Optional

from agent_galaxy.elements import Bounds, UiElement

logger = logging.getLogger(__name__)

MODEL_DIR_ENV = "AGENT_GALAXY_MODEL_DIR"
OMNIPARSER_ONNX_URL = "https://huggingface.co/onnx-community/OmniParser-icon_detect/resolve/main/onnx/model.onnx"
OMNIPARSER_FILENAME = "omniparser_icon_detect.onnx"


def model_dir() -> Path:
    explicit = os.environ.get(MODEL_DIR_ENV, "").strip()
    if explicit:
        return Path(explicit).expanduser()
    xdg = os.environ.get("XDG_CACHE_HOME", "").strip()
    return (Path(xdg).expanduser() if xdg else Path.home() / ".cache") / "agent-galaxy" / "models"


def icons_available() -> bool:
    import importlib.util

    return all(importlib.util.find_spec(p) is not None for p in ("onnxruntime", "numpy"))


def _download(url: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=f".{dest.name}.", suffix=".part", dir=str(dest.parent))
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "agent-galaxy/0.2"})
        with urllib.request.urlopen(req, timeout=60) as resp, os.fdopen(fd, "wb") as out:
            while chunk := resp.read(256 * 1024):
                out.write(chunk)
        os.replace(tmp, dest)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise


def _nms(boxes: Any, scores: Any, iou_threshold: float = 0.42) -> list[int]:
    import numpy as np

    b = np.asarray(boxes, dtype=np.float32)
    s = np.asarray(scores, dtype=np.float32)
    order = s.argsort()[::-1]
    areas = np.maximum(0.0, b[:, 2] - b[:, 0]) * np.maximum(0.0, b[:, 3] - b[:, 1])
    keep: list[int] = []
    while order.size > 0:
        i = int(order[0])
        keep.append(i)
        rest = order[1:]
        xx1 = np.maximum(b[i, 0], b[rest, 0])
        yy1 = np.maximum(b[i, 1], b[rest, 1])
        xx2 = np.minimum(b[i, 2], b[rest, 2])
        yy2 = np.minimum(b[i, 3], b[rest, 3])
        inter = np.maximum(0.0, xx2 - xx1) * np.maximum(0.0, yy2 - yy1)
        iou = inter / np.maximum(1e-6, areas[i] + areas[rest] - inter)
        order = rest[iou < iou_threshold]
    return keep


_LOCK = threading.Lock()
_SESSION: Optional[Any] = None


def _session() -> Any:
    global _SESSION
    with _LOCK:
        if _SESSION is None:
            import onnxruntime as ort

            path = model_dir() / OMNIPARSER_FILENAME
            if not path.is_file():
                logger.info("downloading OmniParser icon_detect -> %s", path)
                _download(OMNIPARSER_ONNX_URL, path)
            so = ort.SessionOptions()
            so.intra_op_num_threads = max(1, min(4, (os.cpu_count() or 4) // 2))
            _SESSION = ort.InferenceSession(str(path), sess_options=so, providers=["CPUExecutionProvider"])
        return _SESSION


def detect_icons(png_path: Path, *, longest_edge: int = 960, min_confidence: float = 0.13) -> list[UiElement]:
    """Return unlabeled clickable boxes (role=button, label=ICON, source=omniparser)."""
    import numpy as np
    from PIL import Image

    with Image.open(png_path) as im:
        rgb = im.convert("RGB")
    w, h = rgb.size
    scale = longest_edge / max(w, h)
    nw = max(32, int(round(w * scale / 32.0)) * 32)
    nh = max(32, int(round(h * scale / 32.0)) * 32)
    inp = (np.asarray(rgb.resize((nw, nh), Image.Resampling.BILINEAR), dtype=np.float32) / 255.0).transpose(2, 0, 1)[None]
    preds = _session().run(None, {"images": inp})[0][0]  # (5, N): cx, cy, w, h, conf
    mask = preds[4] >= min_confidence
    if not np.any(mask):
        return []
    sub = preds[:, mask].T
    sx, sy = w / nw, h / nh
    cx, cy, bw, bh, cf = sub[:, 0], sub[:, 1], sub[:, 2], sub[:, 3], sub[:, 4]
    xyxy = np.stack([
        np.clip((cx - bw / 2) * sx, 0, w), np.clip((cy - bh / 2) * sy, 0, h),
        np.clip((cx + bw / 2) * sx, 0, w), np.clip((cy + bh / 2) * sy, 0, h),
    ], axis=1)
    out: list[UiElement] = []
    for k in _nms(xyxy, cf):
        x1, y1, x2, y2 = (int(round(v)) for v in xyxy[k])
        if x2 > x1 + 8 and y2 > y1 + 8:
            out.append(UiElement("@e0", "ICON", Bounds(x1, y1, x2 - x1, y2 - y1), "button",
                                 confidence=round(float(cf[k]) * 100, 1), source="omniparser"))
    return out

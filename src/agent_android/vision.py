# Ported from minpeter/agent-iphone-experiments src/agent_iphone/vision.py (MIT, Copyright (c) 2026 agent-iphone contributors).
# Changes: Android package/env names, iOS Liquid Glass circle fallback removed, macOS font fallbacks.
"""Neural UI perception (RapidOCR PP-OCRv5 Korean/English + Microsoft OmniParser ONNX) & Cobalt Set-of-Mark (SoM).

Provides:
- ``detect_vision_info()``: Check optional ``onnxruntime`` / ``rapidocr_onnxruntime`` availability and cached weights.
- ``ensure_vision_models()``: Lazily download & cache ONNX weights into ``~/.cache/agent-android/models`` (mode 0700).
- ``extract_vision_elements()``: Run in-memory ``RapidOCR`` (Korean + English) and ``OmniParser`` YOLOv8 icon
  detection concurrently, fusing text labels with textless Liquid Glass / SF Symbol icon buttons into ``@e1..@eN``.
- ``draw_som_markup()``: Render ``#3A5CFF`` Electric Cobalt Set-of-Mark bounding boxes + flush top-left ``0001 LABEL``
  badges aligned 1:1 with ``@e1..@eN`` so lightweight VLM models can act by badge number without coordinate guessing.
"""

from __future__ import annotations

import concurrent.futures
import functools
import importlib.util
import logging
import os
import re
import subprocess
import tempfile
import threading
import urllib.request
from pathlib import Path
from typing import Any, Optional, Sequence

from agent_android.elements import Bounds, UiElement

logger = logging.getLogger(__name__)

VISION_MODEL_DIR_ENV = "AGENT_ANDROID_MODEL_DIR"
VISION_OFFLINE_ENV = "AGENT_ANDROID_OFFLINE_MODELS"

OMNIPARSER_ONNX_URL = (
    "https://huggingface.co/onnx-community/OmniParser-icon_detect/resolve/main/onnx/model.onnx"
)
KOREAN_REC_ONNX_URL = (
    "https://huggingface.co/monkt/paddleocr-onnx/resolve/main/languages/korean/rec.onnx"
)
KOREAN_DICT_URL = (
    "https://huggingface.co/monkt/paddleocr-onnx/resolve/main/languages/korean/dict.txt"
)

OMNIPARSER_FILENAME = "omniparser_icon_detect.onnx"
KOREAN_REC_FILENAME = "korean_rec.onnx"
KOREAN_DICT_FILENAME = "korean_dict.txt"

# Editorial Cobalt Set-of-Mark palette (#3A5CFF)
SOM_COBALT = (58, 92, 255, 255)
SOM_COBALT_LINE = (58, 92, 255, 238)
SOM_WHITE = (255, 255, 255, 255)

_ROLE_BADGE_MAP = {
    "button": "BTN",
    "tab": "TAB",
    "header": "HDR",
    "toggle": "TOGGLE",
    "switch": "TOGGLE",
    "slider": "SLIDER",
    "input": "INPUT",
    "search": "SEARCH",
    "버튼": "BTN",
    "머리말": "HDR",
    "토글": "TOGGLE",
    "조절 가능": "SLIDER",
    "텍스트 필드": "INPUT",
    "검색 필드": "SEARCH",
    "탭": "TAB",
}


def resolve_vision_cache_dir() -> Path:
    """Return the model cache directory (``$AGENT_ANDROID_MODEL_DIR`` or ``~/.cache/agent-android/models``)."""
    explicit = os.environ.get(VISION_MODEL_DIR_ENV, "").strip()
    if explicit:
        return Path(explicit).expanduser()
    xdg_cache = os.environ.get("XDG_CACHE_HOME", "").strip()
    base = Path(xdg_cache).expanduser() if xdg_cache else (Path.home() / ".cache")
    return base / "agent-android" / "models"


def vision_packages_installed() -> bool:
    """Return True if ``onnxruntime``, ``rapidocr_onnxruntime``, and ``numpy`` are installed."""
    return all(
        importlib.util.find_spec(pkg) is not None
        for pkg in ("onnxruntime", "rapidocr_onnxruntime", "numpy")
    )


def _is_offline_mode(omni_cached: bool) -> bool:
    if os.environ.get(VISION_OFFLINE_ENV, "").strip().lower() in ("1", "true", "yes"):
        return True
    # Never trigger live HuggingFace downloads inside isolated pytest temp dirs unless models are pre-seeded
    if "PYTEST_CURRENT_TEST" in os.environ and not omni_cached:
        return True
    return False


def detect_vision_info(cache_dir: Optional[Path] = None) -> dict[str, Any]:
    """Inspect neural vision runtime availability and cached model files without importing heavy modules."""
    pkgs_ok = vision_packages_installed()
    cdir = Path(cache_dir) if cache_dir is not None else resolve_vision_cache_dir()
    omni_ok = (cdir / OMNIPARSER_FILENAME).is_file()
    ko_rec_ok = (cdir / KOREAN_REC_FILENAME).is_file()
    ko_dict_ok = (cdir / KOREAN_DICT_FILENAME).is_file()
    offline = _is_offline_mode(omni_ok)
    return {
        "available": pkgs_ok and (omni_ok or not offline),
        "packages_installed": pkgs_ok,
        "models_cached": bool(omni_ok and ko_rec_ok and ko_dict_ok),
        "omniparser_cached": omni_ok,
        "korean_rec_cached": bool(ko_rec_ok and ko_dict_ok),
        "cache_dir": str(cdir),
        "ocr_engine": "rapidocr-ppocrv5" if pkgs_ok else None,
        "icon_detector": "omniparser-yolov8-onnx" if pkgs_ok else None,
    }


def _atomic_download(url: str, dest: Path, *, timeout: float = 30.0) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    try:
        os.chmod(dest.parent, 0o700)
    except OSError:
        pass
    fd, tmp_name = tempfile.mkstemp(prefix=f".{dest.name}.", suffix=".part", dir=str(dest.parent))
    tmp_path = Path(tmp_name)
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "agent-android/0.1.0"})
        with urllib.request.urlopen(req, timeout=timeout) as resp, os.fdopen(fd, "wb") as out_fp:
            while True:
                chunk = resp.read(256 * 1024)
                if not chunk:
                    break
                out_fp.write(chunk)
        os.chmod(tmp_path, 0o600)
        os.replace(tmp_path, dest)
    except BaseException:
        try:
            os.close(fd)
        except OSError:
            pass
        tmp_path.unlink(missing_ok=True)
        raise


def ensure_vision_models(
    cache_dir: Optional[Path] = None,
    *,
    need_korean: bool = True,
    auto_download: bool = True,
) -> dict[str, Optional[Path]]:
    """Ensure OmniParser & Korean RapidOCR ONNX weights exist in ``cache_dir``."""
    cdir = Path(cache_dir) if cache_dir is not None else resolve_vision_cache_dir()
    omni_path = cdir / OMNIPARSER_FILENAME
    offline = _is_offline_mode(omni_path.is_file())
    allow_dl = auto_download and not offline
    ko_rec_path = cdir / KOREAN_REC_FILENAME
    ko_dict_path = cdir / KOREAN_DICT_FILENAME

    targets: list[tuple[Path, str]] = [(omni_path, OMNIPARSER_ONNX_URL)]
    if need_korean:
        targets.extend(
            [
                (ko_rec_path, KOREAN_REC_ONNX_URL),
                (ko_dict_path, KOREAN_DICT_URL),
            ]
        )

    for path, url in targets:
        if not path.is_file() and allow_dl:
            try:
                logger.info("Downloading vision model %s -> %s", url, path)
                _atomic_download(url, path)
            except Exception as exc:
                logger.warning("Failed to download vision model %s: %s", path.name, exc)

    return {
        "omniparser": omni_path if omni_path.is_file() else None,
        "korean_rec": ko_rec_path if ko_rec_path.is_file() else None,
        "korean_dict": ko_dict_path if ko_dict_path.is_file() else None,
    }


def nms_boxes_xyxy(
    boxes: Any,
    scores: Any,
    *,
    iou_threshold: float = 0.42,
) -> list[int]:
    """Pure-NumPy greedy Non-Maximum Suppression on ``(N, 4)`` ``[x1, y1, x2, y2]`` boxes."""
    import numpy as np

    if len(scores) == 0:
        return []
    b = np.asarray(boxes, dtype=np.float32)
    s = np.asarray(scores, dtype=np.float32)
    order = s.argsort()[::-1]
    areas = np.maximum(0.0, b[:, 2] - b[:, 0]) * np.maximum(0.0, b[:, 3] - b[:, 1])
    keep: list[int] = []

    while order.size > 0:
        idx = int(order[0])
        keep.append(idx)
        if order.size == 1:
            break
        rest = order[1:]
        xx1 = np.maximum(b[idx, 0], b[rest, 0])
        yy1 = np.maximum(b[idx, 1], b[rest, 1])
        xx2 = np.minimum(b[idx, 2], b[rest, 2])
        yy2 = np.minimum(b[idx, 3], b[rest, 3])
        inter = np.maximum(0.0, xx2 - xx1) * np.maximum(0.0, yy2 - yy1)
        iou = inter / np.maximum(1e-6, areas[idx] + areas[rest] - inter)
        order = rest[iou < iou_threshold]
    return keep


class _VisionRuntime:
    """In-process singleton holding warm ONNXRuntime sessions & worker pool."""

    def __init__(self, cache_dir: Optional[Path] = None) -> None:
        import onnxruntime as ort
        from rapidocr_onnxruntime import RapidOCR

        paths = ensure_vision_models(cache_dir=cache_dir, need_korean=True, auto_download=True)
        cpu_cores = os.cpu_count() or 4
        det_threads = max(1, min(4, cpu_cores // 2))

        rec_kwargs: dict[str, Any] = {}
        if paths["korean_rec"] is not None and paths["korean_dict"] is not None:
            rec_kwargs["rec_model_path"] = str(paths["korean_rec"])
            rec_kwargs["rec_keys_path"] = str(paths["korean_dict"])

        # RapidOCR with single-thread Rec sessions fanned out across worker pool for zero OpenMP contention
        self.ocr_engine = RapidOCR(
            use_cls=False,
            det_limit_type="max",
            det_limit_side_len=960,
            rec_batch_num=1,
            intra_op_num_threads=1,
            inter_op_num_threads=1,
            **rec_kwargs,
        )

        # Upgrade Det session to multi-thread for fast full-screen DBNet pass (~180ms)
        det_model_path = self.ocr_engine.text_det.infer.session._model_path  # type: ignore[attr-defined]
        det_so = ort.SessionOptions()
        det_so.intra_op_num_threads = det_threads
        det_so.inter_op_num_threads = 1
        self.ocr_engine.text_det.infer.session = ort.InferenceSession(
            det_model_path,
            sess_options=det_so,
            providers=["CPUExecutionProvider"],
        )

        self.omni_session: Optional[Any] = None
        if paths["omniparser"] is not None:
            omni_so = ort.SessionOptions()
            omni_so.intra_op_num_threads = det_threads
            omni_so.inter_op_num_threads = 1
            self.omni_session = ort.InferenceSession(
                str(paths["omniparser"]),
                sess_options=omni_so,
                providers=["CPUExecutionProvider"],
            )

        self.rec_workers = max(2, min(6, cpu_cores // 2))
        self.pool = concurrent.futures.ThreadPoolExecutor(
            max_workers=self.rec_workers + 1,
            thread_name_prefix="agent-android-vision",
        )


_RUNTIME_LOCK = threading.Lock()
_RUNTIME_INSTANCE: Optional[_VisionRuntime] = None


def _get_vision_runtime(cache_dir: Optional[Path] = None) -> _VisionRuntime:
    global _RUNTIME_INSTANCE
    if _RUNTIME_INSTANCE is not None:
        return _RUNTIME_INSTANCE
    with _RUNTIME_LOCK:
        if _RUNTIME_INSTANCE is None:
            _RUNTIME_INSTANCE = _VisionRuntime(cache_dir=cache_dir)
        return _RUNTIME_INSTANCE


def _run_rapidocr_fast(
    runtime: _VisionRuntime,
    rgb_image: Any,
    *,
    min_confidence: float = 0.50,
) -> list[tuple[Bounds, str, float]]:
    """Run RapidOCR on a downscaled RGB PIL image and map coordinates back to full image size."""
    import numpy as np
    from PIL import Image

    full_w, full_h = rgb_image.size
    max_dim = max(full_w, full_h)
    # Normalize scale toward ~1420px longest side: 0.55x on 3x Retina (fast) and up to 2.0x on tiny/downscaled frames
    ocr_scale = min(2.0, 1420.0 / float(max(1, max_dim)))
    if abs(ocr_scale - 1.0) > 0.08:
        sw = max(32, round(full_w * ocr_scale))
        sh = max(32, round(full_h * ocr_scale))
        resized = rgb_image.resize((sw, sh), Image.Resampling.BILINEAR)
    else:
        sw, sh = full_w, full_h
        resized = rgb_image

    img_bgr = np.asarray(resized, dtype=np.uint8)[:, :, ::-1].copy()
    eng = runtime.ocr_engine

    raw_h, raw_w = img_bgr.shape[:2]
    op_record: dict[str, Any] = {}
    img_p, rh, rw = eng.preprocess(img_bgr)
    op_record["preprocess"] = {"ratio_h": rh, "ratio_w": rw}
    img_p, op_record = eng.maybe_add_letterbox(img_p, op_record)
    dt_boxes, _ = eng.auto_text_det(img_p)
    if dt_boxes is None or len(dt_boxes) == 0:
        return []

    crops = eng.get_crop_img_list(img_p, dt_boxes)
    n_workers = min(runtime.rec_workers, len(crops))
    if n_workers <= 1:
        rec_list, _ = eng.text_rec(crops, False)
    else:
        chunks = [crops[i::n_workers] for i in range(n_workers)]
        futs = [runtime.pool.submit(eng.text_rec, ch, False) for ch in chunks if ch]
        rec_list = [("", 0.0)] * len(crops)
        for worker_idx, fut in enumerate(futs):
            chunk_res, _ = fut.result()
            for j, val in enumerate(chunk_res):
                rec_list[worker_idx + j * n_workers] = val

    orig_boxes = eng._get_origin_points(dt_boxes, op_record, raw_h, raw_w)
    inv_x = float(full_w) / float(sw)
    inv_y = float(full_h) / float(sh)

    detected: list[tuple[Bounds, str, float]] = []
    for poly, (text, score) in zip(orig_boxes, rec_list):
        cleaned = (text or "").strip()
        conf = float(score or 0.0)
        if not cleaned or conf < min_confidence:
            continue
        xs = [float(pt[0]) * inv_x for pt in poly]
        ys = [float(pt[1]) * inv_y for pt in poly]
        x1 = max(0, int(round(min(xs))))
        y1 = max(0, int(round(min(ys))))
        x2 = min(full_w, int(round(max(xs))))
        y2 = min(full_h, int(round(max(ys))))
        if x2 <= x1 or y2 <= y1:
            continue
        detected.append((Bounds(x=x1, y=y1, width=x2 - x1, height=y2 - y1), cleaned, round(conf * 100.0, 1)))
    return detected


def _run_omniparser_fast(
    runtime: _VisionRuntime,
    rgb_image: Any,
    *,
    longest_edge: int = 960,
    min_confidence: float = 0.13,
) -> list[tuple[Bounds, float]]:
    """Run Microsoft OmniParser YOLOv8 ONNX icon/UI detector with aspect-preserving stride-32 scaling."""
    import numpy as np
    from PIL import Image

    if runtime.omni_session is None:
        return []
    full_w, full_h = rgb_image.size
    scale = float(longest_edge) / float(max(full_w, full_h))
    nw = max(32, int(round(full_w * scale / 32.0)) * 32)
    nh = max(32, int(round(full_h * scale / 32.0)) * 32)

    resized = rgb_image.resize((nw, nh), Image.Resampling.BILINEAR)
    inp = (np.asarray(resized, dtype=np.float32) / 255.0).transpose(2, 0, 1)[None, ...]
    preds = runtime.omni_session.run(None, {"images": inp})[0][0]  # (5, N): cx, cy, w, h, conf

    scores = preds[4]
    mask = scores >= min_confidence
    if not np.any(mask):
        return []

    sub = preds[:, mask].T
    sx = float(full_w) / float(nw)
    sy = float(full_h) / float(nh)
    cx, cy, bw, bh, cf = sub[:, 0], sub[:, 1], sub[:, 2], sub[:, 3], sub[:, 4]
    xyxy = np.stack(
        [
            np.clip((cx - bw * 0.5) * sx, 0.0, float(full_w)),
            np.clip((cy - bh * 0.5) * sy, 0.0, float(full_h)),
            np.clip((cx + bw * 0.5) * sx, 0.0, float(full_w)),
            np.clip((cy + bh * 0.5) * sy, 0.0, float(full_h)),
        ],
        axis=1,
    )
    keep = nms_boxes_xyxy(xyxy, cf, iou_threshold=0.42)
    results: list[tuple[Bounds, float]] = []
    for k in keep:
        x1, y1, x2, y2 = xyxy[k]
        ix1, iy1, ix2, iy2 = int(round(x1)), int(round(y1)), int(round(x2)), int(round(y2))
        if ix2 > ix1 + 8 and iy2 > iy1 + 8:
            results.append((Bounds(x=ix1, y=iy1, width=ix2 - ix1, height=iy2 - iy1), round(float(cf[k]) * 100.0, 1)))
    return results


_BOGUS_ICON_TEXT_RE = re.compile(r"^(?:[|!1Il0O·•.,:;~^_=/\\<>#*@©®]{1,5}|\|r\d+|8[134])$")


def fuse_text_and_icons(
    text_items: Sequence[tuple[Bounds, str, float]],
    icon_items: Sequence[tuple[Bounds, float]],
    *,
    image_width: int,
    image_height: int,
    is_cropped_region: bool = False,
) -> list[UiElement]:
    """Merge RapidOCR text lines with OmniParser UI icon/pill boxes into clean ``@e1..@eN`` elements.

    - Single short text labels inside a detected pill/button adopt ``role='button'`` and pill bounds.
    - Textless Liquid Glass / toolbar / tabbar / action icons become ``role='button', label='ICON'`` elements.
    - Status-bar system glyphs (signal/battery) and container-spanning boxes are suppressed.
    """
    is_tall_screen = (not is_cropped_region) and image_height >= 1400 and image_height > image_width
    status_bar_y = int(image_height * 0.050) if is_tall_screen else 0
    home_bar_y = int(image_height * 0.978) if is_tall_screen else image_height

    # 1. Clean text detections (drop system status-bar clock/battery & bottom-bar icon misreads)
    top_clock_y = int(image_height * 0.033) if is_tall_screen else 0
    cleaned_texts: list[dict[str, Any]] = []
    for bounds, label, conf in text_items:
        cx, cy = bounds.center
        if is_tall_screen and cy < top_clock_y:
            continue
        if is_tall_screen and cy < int(image_height * 0.055) and cx > int(image_width * 0.70):
            continue
        if is_tall_screen and cy < status_bar_y and _BOGUS_ICON_TEXT_RE.match(label):
            continue
        if is_tall_screen and cy >= int(image_height * 0.89):
            has_hangul = any("\uac00" <= ch <= "\ud7a3" for ch in label)
            alpha_cnt = sum(1 for ch in label if ch.isalpha())
            if not has_hangul and alpha_cnt <= 2 and conf < 92.0:
                continue
        if _BOGUS_ICON_TEXT_RE.match(label) and conf < 75.0:
            continue
        clean_lbl = re.sub(r"^[·•∙⋅\s]+", "", label).strip() or label
        cleaned_texts.append(
            {
                "bounds": bounds,
                "label": clean_lbl,
                "confidence": conf,
                "role": "text",
                "source": "rapidocr",
            }
        )

    # 2. Evaluate OmniParser boxes against cleaned text boxes
    pure_icons: list[dict[str, Any]] = []
    for ibounds, icon_conf in icon_items:
        icx, icy = ibounds.center
        # Filter container-spanning or tiny noise boxes
        if ibounds.width > int(image_width * 0.48) or ibounds.height > int(image_height * 0.14):
            continue
        if ibounds.width < 22 or ibounds.height < 20:
            continue
        if is_tall_screen and (icy < status_bar_y or icy > home_bar_y):
            continue

        in_chrome = (not is_tall_screen) or (icy <= int(image_height * 0.18)) or (icy >= int(image_height * 0.81))
        min_conf_pct = 13.0 if in_chrome else 26.0
        if icon_conf < min_conf_pct:
            continue

        # Check overlap with detected text lines
        overlapping_text_idxs: list[int] = []
        ix2, iy2 = ibounds.x + ibounds.width, ibounds.y + ibounds.height
        i_area = max(1, ibounds.width * ibounds.height)
        for ti, t_item in enumerate(cleaned_texts):
            tb: Bounds = t_item["bounds"]
            tx2, ty2 = tb.x + tb.width, tb.y + tb.height
            ox1, oy1 = max(ibounds.x, tb.x), max(ibounds.y, tb.y)
            ox2, oy2 = min(ix2, tx2), min(iy2, ty2)
            if ox2 > ox1 and oy2 > oy1:
                inter = (ox2 - ox1) * (oy2 - oy1)
                t_area = max(1, tb.width * tb.height)
                if inter / t_area >= 0.35 or inter / i_area >= 0.35:
                    overlapping_text_idxs.append(ti)

        if len(overlapping_text_idxs) == 1:
            t_item = cleaned_texts[overlapping_text_idxs[0]]
            tb = t_item["bounds"]
            # If OmniParser detected a tight button/pill around one short label, upgrade it to a button!
            if len(t_item["label"]) <= 22 and ibounds.width <= int(image_width * 0.44):
                ux1 = min(tb.x, ibounds.x)
                uy1 = min(tb.y, ibounds.y)
                ux2 = max(tb.x + tb.width, ix2)
                uy2 = max(tb.y + tb.height, iy2)
                t_item["bounds"] = Bounds(x=ux1, y=uy1, width=ux2 - ux1, height=uy2 - uy1)
                t_item["role"] = "button"
            continue

        if len(overlapping_text_idxs) >= 2:
            # Multi-line text card / weather column already represented by text elements
            continue

        pure_icons.append(
            {
                "bounds": ibounds,
                "label": "ICON",
                "confidence": icon_conf,
                "role": "button",
                "source": "omniparser",
            }
        )

    # 3. Merge wrapped lines of the same multi-line body paragraph / wrapped row title
    cleaned_texts.sort(key=lambda it: (it["bounds"].y, it["bounds"].x))
    merged_texts: list[dict[str, Any]] = []
    min_wrap_width = int(image_width * 0.44)
    max_left_delta = max(16, int(image_width * 0.025))
    max_v_gap = max(12, int(image_height * 0.008))

    for item in cleaned_texts:
        if item["role"] == "text" and merged_texts:
            prev = merged_texts[-1]
            pb: Bounds = prev["bounds"]
            cb: Bounds = item["bounds"]
            v_gap = cb.y - (pb.y + pb.height)
            if (
                prev["role"] == "text"
                and pb.width >= min_wrap_width
                and (-10 <= v_gap <= max_v_gap)
                and abs(cb.x - pb.x) <= max_left_delta
                and cb.height <= max(24, int(image_height * 0.032))
            ):
                nx1 = min(pb.x, cb.x)
                ny1 = min(pb.y, cb.y)
                nx2 = max(pb.x + pb.width, cb.x + cb.width)
                ny2 = max(pb.y + pb.height, cb.y + cb.height)
                prev["bounds"] = Bounds(x=nx1, y=ny1, width=nx2 - nx1, height=ny2 - ny1)
                prev["label"] = f"{prev['label']} {item['label']}".strip()
                prev["confidence"] = round((prev["confidence"] + item["confidence"]) * 0.5, 1)
                continue
        merged_texts.append(item)

    combined = merged_texts + pure_icons
    row_band = max(16, int(round(image_height * 0.014)))
    combined.sort(key=lambda item: (item["bounds"].y // row_band, item["bounds"].x))

    return [
        UiElement(
            ref=f"@e{idx}",
            label=item["label"],
            bounds=item["bounds"],
            role=item["role"],
            confidence=item["confidence"],
            source=item["source"],
        )
        for idx, item in enumerate(combined, start=1)
    ]


def _detect_chrome_circle_fallback(
    rgb_image: Any,
    existing_elements: Sequence[UiElement],
) -> list[UiElement]:
    """Catch ultra-thin single-glyph glass buttons (like '+' in chat composer) if missed by YOLOv8."""
    from PIL import ImageChops, ImageFilter

    full_w, full_h = rgb_image.size
    if full_h < 1400 or full_h <= full_w:
        return []

    # Only scan the composer / bottom bar strip (y = 0.80H .. 0.90H) for isolated '+' / action glyphs
    y_lo = int(full_h * 0.81)
    y_hi = int(full_h * 0.90)
    strip = rgb_image.crop((0, y_lo, full_w, y_hi)).convert("L")
    sw, sh = strip.size
    bg = strip.filter(ImageFilter.BoxBlur(22))
    diff = ImageChops.difference(strip, bg).point(lambda p: 255 if p >= 36 else 0)
    dilated = diff.filter(ImageFilter.MaxFilter(5))
    raw = dilated.tobytes()

    # Divide horizontally into 24px columns to spot compact isolated glyphs not covered by existing elements
    extras: list[Bounds] = []
    visited = bytearray(sw * sh)
    from collections import deque

    for idx in range(sw * sh):
        if not raw[idx] or visited[idx]:
            continue
        visited[idx] = 1
        q = deque([idx])
        min_x = max_x = idx % sw
        min_y = max_y = idx // sw
        area = 0
        while q:
            cur = q.popleft()
            area += 1
            cx, cy = cur % sw, cur // sw
            if cx < min_x:
                min_x = cx
            if cx > max_x:
                max_x = cx
            if cy < min_y:
                min_y = cy
            if cy > max_y:
                max_y = cy
            for ny in range(max(0, cy - 1), min(sh, cy + 2)):
                noff = ny * sw
                for nx in range(max(0, cx - 1), min(sw, cx + 2)):
                    ni = noff + nx
                    if raw[ni] and not visited[ni]:
                        visited[ni] = 1
                        q.append(ni)
        bw = max_x - min_x + 1
        bh = max_y - min_y + 1
        if not (24 <= bw <= 90 and 24 <= bh <= 90 and area >= 140):
            continue
        fx = min_x
        fy = y_lo + min_y
        fcx, fcy = fx + bw // 2, fy + bh // 2
        # Skip if near any existing element
        already_covered = False
        for el in existing_elements:
            eb = el.bounds
            if (eb.x - 36) <= fcx <= (eb.x + eb.width + 36) and (eb.y - 36) <= fcy <= (eb.y + eb.height + 36):
                already_covered = True
                break
        if not already_covered:
            box_sz = max(72, bw + 24, bh + 24)
            bx = max(4, fcx - box_sz // 2)
            by = max(y_lo, fcy - box_sz // 2)
            extras.append(Bounds(x=bx, y=by, width=min(full_w - bx - 4, box_sz), height=min(full_h - by - 4, box_sz)))

    if not extras:
        return list(existing_elements)

    all_items = list(existing_elements) + [
        UiElement(ref="@e0", label="ICON", bounds=b, role="button", confidence=75.0, source="omniparser")
        for b in extras
    ]
    row_band = max(16, int(round(full_h * 0.014)))
    all_items.sort(key=lambda el: (el.bounds.y // row_band, el.bounds.x))
    return [
        UiElement(
            ref=f"@e{idx}",
            label=el.label,
            bounds=el.bounds,
            role=el.role,
            identifier=el.identifier,
            value=el.value,
            confidence=el.confidence,
            source=el.source,
        )
        for idx, el in enumerate(all_items, start=1)
    ]


def extract_vision_elements(
    png_path: Path,
    *,
    lang: Optional[str] = None,
    offset_x: int = 0,
    offset_y: int = 0,
    min_text_confidence: float = 0.50,
    min_icon_confidence: float = 0.13,
    cache_dir: Optional[Path] = None,
) -> list[UiElement]:
    """Extract both Korean/English text and textless UI icon buttons via RapidOCR + OmniParser ONNX."""
    from PIL import Image

    runtime = _get_vision_runtime(cache_dir=cache_dir)
    with Image.open(png_path) as im:
        rgb = im.convert("RGB")
        width, height = rgb.size

    # Run OmniParser icon detection concurrently while RapidOCR executes Det + Rec
    omni_future = runtime.pool.submit(
        _run_omniparser_fast,
        runtime,
        rgb,
        min_confidence=min_icon_confidence,
    )
    text_items = _run_rapidocr_fast(runtime, rgb, min_confidence=min_text_confidence)
    icon_items = omni_future.result()

    is_cropped = bool(offset_x != 0 or offset_y != 0)
    elements = fuse_text_and_icons(
        text_items,
        icon_items,
        image_width=width,
        image_height=height,
        is_cropped_region=is_cropped,
    )

    if offset_x == 0 and offset_y == 0:
        return elements

    return [
        UiElement(
            ref=el.ref,
            label=el.label,
            bounds=Bounds(
                x=el.bounds.x + offset_x,
                y=el.bounds.y + offset_y,
                width=el.bounds.width,
                height=el.bounds.height,
            ),
            role=el.role,
            identifier=el.identifier,
            value=el.value,
            confidence=el.confidence,
            source=el.source,
        )
        for el in elements
    ]


@functools.lru_cache(maxsize=8)
def _load_som_fonts(size: int) -> tuple[Any, Any]:
    """Load crisp monospace ASCII font + CJK Korean fallback font (LRU-cached)."""
    from PIL import ImageFont

    mono_candidates = (
        "/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Medium.ttf",
        "/usr/share/fonts/TTF/JetBrainsMono-Medium.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Monaco.ttf",
    )
    mono_font = None
    for path in mono_candidates:
        if os.path.exists(path):
            try:
                mono_font = ImageFont.truetype(path, size)
                break
            except OSError:
                continue

    ko_font = None
    try:
        ko_path = subprocess.run(
            ["fc-match", ":lang=ko", "-f", "%{file}"],
            capture_output=True,
            text=True,
            timeout=2.0,
            check=False,
        ).stdout.strip()
        if ko_path and os.path.exists(ko_path):
            ko_font = ImageFont.truetype(ko_path, size)
    except Exception:
        ko_font = None

    if ko_font is None:
        for path in ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "/usr/share/fonts/truetype/nanum/NanumGothic.ttf"):
            if os.path.exists(path):
                try:
                    ko_font = ImageFont.truetype(path, size)
                    break
                except OSError:
                    continue
    fallback = ImageFont.load_default()
    resolved_ko = ko_font or mono_font or fallback
    resolved_mono = mono_font or resolved_ko
    return resolved_mono, resolved_ko


def _measure_som_text(draw: Any, text: str, mono_font: Any, ko_font: Any, *, space_adv: int) -> tuple[int, int]:
    w = 0
    h = 10
    for ch in text:
        font = mono_font if ord(ch) < 128 else ko_font
        bb = draw.textbbox((0, 0), ch, font=font)
        adv = max(bb[2] - bb[0], space_adv if ch == " " else 0)
        w += adv + (1 if ord(ch) < 128 else 0)
        h = max(h, bb[3] - bb[1])
    return w, h


def _draw_som_text(
    draw: Any,
    xy: tuple[int, int],
    text: str,
    mono_font: Any,
    ko_font: Any,
    fill: tuple[int, int, int, int],
    *,
    space_adv: int,
) -> None:
    x, y = xy
    for ch in text:
        font = mono_font if ord(ch) < 128 else ko_font
        draw.text((x, y), ch, font=font, fill=fill)
        bb = draw.textbbox((0, 0), ch, font=font)
        adv = max(bb[2] - bb[0], space_adv if ch == " " else 0)
        x += adv + (1 if ord(ch) < 128 else 0)


def draw_som_markup(
    image_path: str | Path,
    elements: Sequence[UiElement | dict[str, Any]],
    output_path: str | Path | None = None,
) -> str:
    """Overlay ``#3A5CFF`` Electric Cobalt Set-of-Mark boxes & ``0001 LABEL`` badges onto ``image_path``.

    Badge numbers correspond strictly 1:1 with ``@eN`` refs (``@e8`` -> ``0008``), and font/stroke
    dimensions scale proportionally to image height so downscaled MCP inline images (``max_dim=1024``)
    remain sharp and effortless for lightweight models (e.g., ``flash-lite``) to read.
    """
    from PIL import Image, ImageDraw

    src = Path(image_path)
    dest = Path(output_path) if output_path is not None else src.with_name(f"{src.stem}_som{src.suffix or '.png'}")
    dest.parent.mkdir(parents=True, exist_ok=True)

    with Image.open(src) as im:
        base_rgba = im.convert("RGBA")

    width, height = base_rgba.size
    overlay = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    draw = ImageDraw.Draw(overlay)

    scale_f = max(1.0, float(height) / 1360.0)
    font_size = max(11, int(round(12.0 * scale_f)))
    line_width = max(1, int(round(1.35 * scale_f)))
    pad_box = max(2, int(round(3.0 * scale_f)))
    pad_x = max(4, int(round(6.0 * scale_f)))
    pad_y = max(2, int(round(3.0 * scale_f)))
    space_adv = max(5, int(round(6.5 * scale_f)))

    mono_font, ko_font = _load_som_fonts(font_size)

    parsed_els: list[UiElement] = [
        el if isinstance(el, UiElement) else UiElement.from_dict(el)
        for el in elements
    ]

    placed_tabs: list[tuple[int, int, int, int]] = []

    def _overlaps_placed(cand: tuple[int, int, int, int]) -> bool:
        cx0, cy0, cx1, cy1 = cand
        for px0, py0, px1, py1 in placed_tabs:
            if not (cx1 + 2 < px0 or cx0 - 2 > px1 or cy1 + 1 < py0 or cy0 - 1 > py1):
                return True
        return False

    # Draw 1px/Retina crisp cobalt hairline boxes first so badges always sit cleanly above hairlines
    box_coords: list[tuple[UiElement, int, int, int, int]] = []
    for el in parsed_els:
        b = el.bounds
        x0 = max(1, b.x - pad_box)
        y0 = max(1, b.y - pad_box)
        x1 = min(width - 2, b.x + b.width + pad_box)
        y1 = min(height - 2, b.y + b.height + pad_box)
        if x1 <= x0 + 4 or y1 <= y0 + 4:
            continue
        draw.rectangle((x0, y0, x1, y1), outline=SOM_COBALT_LINE, fill=None, width=line_width)
        box_coords.append((el, x0, y0, x1, y1))

    def _covers_other_box(cand: tuple[int, int, int, int], own_idx: int) -> bool:
        cx0, cy0, cx1, cy1 = cand
        c_area = max(1, (cx1 - cx0) * (cy1 - cy0))
        for idx, (_other_el, ox0, oy0, ox1, oy1) in enumerate(box_coords):
            if idx == own_idx:
                continue
            ix0, iy0 = max(cx0, ox0), max(cy0, oy0)
            ix1, iy1 = min(cx1, ox1), min(cy1, oy1)
            if ix1 > ix0 and iy1 > iy0 and ((ix1 - ix0) * (iy1 - iy0)) / c_area >= 0.20:
                return True
        return False

    # Place flush rectangular #3A5CFF badges (never jumping onto neighboring columns!)
    for own_idx, (el, x0, y0, x1, y1) in enumerate(box_coords):
        digits = "".join(ch for ch in el.ref if ch.isdigit())
        code = f"{int(digits):04d}" if digits else el.ref.upper()

        clean_lbl = " ".join((el.label or "").split()).upper()
        if len(clean_lbl) > 12:
            clean_lbl = clean_lbl[:11] + "…"

        role_suffix = ""
        mapped_role = _ROLE_BADGE_MAP.get((el.role or "").strip().lower(), "")
        if mapped_role and clean_lbl != "ICON":
            role_suffix = f"·{mapped_role}"

        full_text = f"{code} {clean_lbl}{role_suffix}".strip()
        compact_text = code

        tw_full, th_full = _measure_som_text(draw, full_text, mono_font, ko_font, space_adv=space_adv)
        fw, fh = tw_full + pad_x * 2, th_full + pad_y * 2
        tw_cmp, th_cmp = _measure_som_text(draw, compact_text, mono_font, ko_font, space_adv=space_adv)
        cw, ch_h = tw_cmp + pad_x * 2, th_cmp + pad_y * 2

        tx_full = min(x0, max(1, width - fw - 1))
        tx_cmp = min(x0, max(1, width - cw - 1))
        ty_top_f = y0 - fh if y0 - fh >= 1 else y0
        ty_top_c = y0 - ch_h if y0 - ch_h >= 1 else y0
        ty_bot_f = min(height - fh - 1, y1)
        ty_bot_c = min(height - ch_h - 1, y1)

        candidates: list[tuple[str, tuple[int, int, int, int], bool]] = [
            (full_text, (tx_full, ty_top_f, tx_full + fw, ty_top_f + fh), True),
            (compact_text, (tx_cmp, ty_top_c, tx_cmp + cw, ty_top_c + ch_h), True),
            (full_text, (tx_full, ty_bot_f, tx_full + fw, ty_bot_f + fh), True),
            (compact_text, (tx_cmp, ty_bot_c, tx_cmp + cw, ty_bot_c + ch_h), True),
        ]
        if x0 >= cw + 3:
            candidates.append((compact_text, (x0 - cw, y0, x0, y0 + ch_h), True))
        # Relax box-cover check if tightly packed, still avoiding badge-to-badge overlap
        candidates.extend(
            [
                (compact_text, (tx_cmp, ty_top_c, tx_cmp + cw, ty_top_c + ch_h), False),
                (compact_text, (tx_cmp, ty_bot_c, tx_cmp + cw, ty_bot_c + ch_h), False),
            ]
        )

        chosen_txt = compact_text
        chosen_box = (tx_cmp, ty_top_c, tx_cmp + cw, ty_top_c + ch_h)
        for cand_txt, cand_box, check_box in candidates:
            if _overlaps_placed(cand_box):
                continue
            if check_box and _covers_other_box(cand_box, own_idx):
                continue
            chosen_txt = cand_txt
            chosen_box = cand_box
            break

        placed_tabs.append(chosen_box)
        draw.rectangle(chosen_box, fill=SOM_COBALT, outline=None)
        _draw_som_text(
            draw,
            (chosen_box[0] + pad_x, chosen_box[1] + pad_y - 1),
            chosen_txt,
            mono_font,
            ko_font,
            SOM_WHITE,
            space_adv=space_adv,
        )

    composited = Image.alpha_composite(base_rgba, overlay).convert("RGB")
    ext = dest.suffix.lower()
    if ext in (".jpg", ".jpeg"):
        composited.save(dest, format="JPEG", quality=90)
    else:
        composited.save(dest, format="PNG", compress_level=1)
    return str(dest.resolve())

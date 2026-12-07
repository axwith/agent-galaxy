"""Natural-language grounding with a local UI-Venus model (MLX, Apple Silicon).

"검색 버튼" + screenshot -> click point. The model reads the screen itself, so no OCR is needed.
Default: mlx-community/UI-Venus-1.5-2B-6bit (measured 2026-12-06 on ScreenSpot-v2 mobile/iOS:
95.0% point-in-box, ~0.86 s median on M1 Ultra). Override with AGENT_GALAXY_GROUNDING_MODEL.
"""

from __future__ import annotations

import os
import re
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Optional

MODEL_ENV = "AGENT_GALAXY_GROUNDING_MODEL"
DEFAULT_MODEL = "mlx-community/UI-Venus-1.5-2B-6bit"
MAX_PIXELS = 1280 * 28 * 28

VENUS_PROMPT = (
    "Output the center point of the position corresponding to the following instruction: \n{}. \n\n"
    "The output should just be the coordinates of a point, in the format [x,y]."
)


def grounding_available() -> bool:
    import importlib.util

    return importlib.util.find_spec("mlx_vlm") is not None


@dataclass
class GroundResult:
    x: int
    y: int
    raw: str
    model: str
    ms: float

    def to_dict(self) -> dict[str, Any]:
        return {"x": self.x, "y": self.y, "raw": self.raw, "model": self.model, "ms": round(self.ms, 1)}


def parse_point(text: str) -> Optional[tuple[float, float]]:
    """Parse '[x,y]' (0-1000 normalized) or a '[x1,y1,x2,y2]' box (returns its center)."""
    text = re.sub(r"<think>.*?</think>", "", text, flags=re.S)
    nums = re.findall(r"\[\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)(?:\s*,\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?))?\s*\]", text)
    if not nums:
        return None
    a = [float(v) for v in nums[0] if v != ""]
    return ((a[0] + a[2]) / 2, (a[1] + a[3]) / 2) if len(a) == 4 else (a[0], a[1])


class Grounder:
    def __init__(self, repo: Optional[str] = None) -> None:
        from mlx_vlm import load

        self.repo = repo or os.environ.get(MODEL_ENV, "").strip() or DEFAULT_MODEL
        self.model, self.processor = load(self.repo)
        self._lock = threading.Lock()

    def locate(self, image_path: Path, instruction: str) -> Optional[GroundResult]:
        from mlx_vlm import generate
        from mlx_vlm.prompt_utils import apply_chat_template
        from PIL import Image

        with Image.open(image_path) as im:
            rgb = im.convert("RGB")
        w, h = rgb.size
        s = (MAX_PIXELS / (w * h)) ** 0.5
        if s < 1:
            rgb = rgb.resize((max(28, round(w * s)), max(28, round(h * s))), Image.Resampling.LANCZOS)
        prompt = apply_chat_template(self.processor, self.model.config, VENUS_PROMPT.replace("{}", instruction),
                                     num_images=1, enable_thinking=False)
        with self._lock:
            t = time.perf_counter()
            res = generate(self.model, self.processor, prompt, image=[rgb], max_tokens=48, temperature=0.0, verbose=False)
            ms = (time.perf_counter() - t) * 1000
        text = res.text if hasattr(res, "text") else str(res)
        pt = parse_point(text)
        if pt is None:
            return None
        x = int(round(min(max(pt[0], 0), 1000) / 1000 * w))
        y = int(round(min(max(pt[1], 0), 1000) / 1000 * h))
        return GroundResult(x, y, text.strip()[:80], self.repo, ms)


_G: Optional[Grounder] = None
_G_LOCK = threading.Lock()


def get_grounder() -> Grounder:
    global _G
    with _G_LOCK:
        if _G is None:
            if not grounding_available():
                raise RuntimeError("grounding needs mlx-vlm (Apple Silicon): uv tool install 'agent-galaxy[grounding]'")
            _G = Grounder()
        return _G

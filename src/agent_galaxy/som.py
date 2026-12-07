# Ported from minpeter/agent-iphone-experiments src/agent_iphone/vision.py (MIT, Copyright (c) 2026 agent-iphone contributors).
# Changes: Android package/env names, iOS Liquid Glass circle fallback removed, macOS font fallbacks.
"""Set-of-Mark overlay: cobalt boxes + 0001 badges aligned 1:1 with @eN refs."""

from __future__ import annotations

import functools
import os
import subprocess
from pathlib import Path
from typing import Any, Sequence

from agent_galaxy.elements import UiElement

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

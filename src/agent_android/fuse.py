"""Fuse accessibility-tree elements with vision (OCR + OmniParser) elements.

The tree is authoritative when present (exact bounds, resource ids, state). Vision fills the gaps the
tree cannot see: WebView/Canvas/Flutter/game surfaces and textless icons exposed without labels.
"""

from __future__ import annotations

from typing import Sequence

from agent_android.elements import UiElement, renumber


def _covered(v: UiElement, tree: Sequence[UiElement]) -> bool:
    vb = v.bounds
    cx, cy = vb.center
    for t in tree:
        tb = t.bounds
        # A big container (e.g., full-screen WebView/root) must not swallow everything inside it.
        if tb.area > vb.area * 25:
            continue
        if tb.contains(cx, cy) or tb.iou(vb) >= 0.3:
            return True
    return False


def _label_unlabeled(tree: list[UiElement], vision: Sequence[UiElement]) -> list[UiElement]:
    """Give tree nodes with no text (label 'ICON') the OCR text found inside them, if any."""
    out = []
    for t in tree:
        if t.label == "ICON":
            texts = [v.label for v in vision if v.label != "ICON" and t.bounds.contains(*v.bounds.center)]
            if texts:
                t = UiElement(t.ref, " ".join(texts[:3]), t.bounds, t.role, t.identifier, t.value,
                              t.confidence, "tree+ocr", dict(t.attrs))
        out.append(t)
    return out


def fuse(tree: Sequence[UiElement], vision: Sequence[UiElement], *, image_height: int) -> list[UiElement]:
    tree_list = _label_unlabeled(list(tree), vision)
    extras = [v for v in vision if not _covered(v, tree_list)]
    return renumber(tree_list + extras, image_height)


def tree_coverage_gap(tree: Sequence[UiElement], vision: Sequence[UiElement]) -> dict:
    """Diagnostic: how many vision-detected targets the tree misses (drives 'does this app need vision')."""
    missed = [v for v in vision if not _covered(v, tree)]
    return {
        "tree_elements": len(tree),
        "vision_elements": len(vision),
        "vision_only": len(missed),
        "vision_only_ratio": round(len(missed) / len(vision), 3) if vision else 0.0,
    }

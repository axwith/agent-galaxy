"""UI element data model shared by the accessibility tree, vision and Set-of-Mark layers.

Bounds/UiElement shapes follow minpeter/agent-iphone-experiments ocr.py (MIT) so refs (@e1..@eN)
and SoM badges (0001..) stay compatible between the iPhone and Android tools.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Optional


@dataclass(frozen=True)
class Bounds:
    x: int
    y: int
    width: int
    height: int

    @property
    def center(self) -> tuple[int, int]:
        return (self.x + self.width // 2, self.y + self.height // 2)

    @property
    def x2(self) -> int:
        return self.x + self.width

    @property
    def y2(self) -> int:
        return self.y + self.height

    @property
    def area(self) -> int:
        return max(0, self.width) * max(0, self.height)

    def contains(self, px: int, py: int) -> bool:
        return self.x <= px <= self.x2 and self.y <= py <= self.y2

    def iou(self, other: "Bounds") -> float:
        ix = max(0, min(self.x2, other.x2) - max(self.x, other.x))
        iy = max(0, min(self.y2, other.y2) - max(self.y, other.y))
        inter = ix * iy
        union = self.area + other.area - inter
        return inter / union if union > 0 else 0.0

    def to_dict(self) -> dict[str, int]:
        return {"x": self.x, "y": self.y, "width": self.width, "height": self.height}


@dataclass(frozen=True)
class UiElement:
    ref: str
    label: str
    bounds: Bounds
    role: str = "text"
    identifier: Optional[str] = None
    value: Optional[str] = None
    confidence: Optional[float] = None
    source: str = "ocr"
    attrs: dict[str, Any] = field(default_factory=dict, compare=False)

    @property
    def center(self) -> tuple[int, int]:
        return self.bounds.center

    def with_ref(self, ref: str) -> "UiElement":
        return UiElement(ref, self.label, self.bounds, self.role, self.identifier, self.value,
                         self.confidence, self.source, dict(self.attrs))

    def to_dict(self) -> dict[str, Any]:
        cx, cy = self.center
        d = {
            "ref": self.ref,
            "role": self.role,
            "identifier": self.identifier,
            "label": self.label,
            "value": self.value,
            "bounds": self.bounds.to_dict(),
            "center": {"x": cx, "y": cy},
            "confidence": self.confidence,
            "source": self.source,
        }
        if self.attrs:
            d["attrs"] = self.attrs
        return d

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "UiElement":
        b = data["bounds"]
        return cls(
            ref=str(data["ref"]),
            label=str(data.get("label", "")),
            bounds=Bounds(x=int(b["x"]), y=int(b["y"]), width=int(b["width"]), height=int(b["height"])),
            role=str(data.get("role", "text")),
            identifier=data.get("identifier"),
            value=data.get("value"),
            confidence=data.get("confidence"),
            source=str(data.get("source", "ocr")),
            attrs=dict(data.get("attrs") or {}),
        )


def renumber(elements: list[UiElement], image_height: int) -> list[UiElement]:
    """Sort top-to-bottom / left-to-right in row bands and assign @e1..@eN."""
    row_band = max(16, int(round(image_height * 0.014)))
    ordered = sorted(elements, key=lambda el: (el.bounds.y // row_band, el.bounds.x))
    return [el.with_ref(f"@e{i}") for i, el in enumerate(ordered, start=1)]


def normalize_ref(ref: str) -> str:
    """Accept '@e4', 'e4', '4', '0004' and return '@e4'."""
    raw = str(ref).strip().lower()
    if raw.startswith("@"):
        raw = raw[1:]
    if raw.startswith("e"):
        raw = raw[1:]
    if not raw.isdigit():
        raise ValueError(f"not an element ref: {ref!r}")
    return f"@e{int(raw)}"

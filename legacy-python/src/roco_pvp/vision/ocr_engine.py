"""RapidOCR wrapper, ROI preprocessing, and regex parsers for game HUD elements."""

from __future__ import annotations

import re
from typing import Iterable

import cv2
import numpy as np
from rapidocr_onnxruntime import RapidOCR


def crop_norm(img: np.ndarray, box: Iterable[float]) -> np.ndarray:
    """Crop a normalized [x1, y1, x2, y2] region from BGR image."""
    h, w = img.shape[:2]
    x1, y1, x2, y2 = box
    px1 = max(0, min(w - 1, int(round(x1 * w))))
    py1 = max(0, min(h - 1, int(round(y1 * h))))
    px2 = max(px1 + 1, min(w, int(round(x2 * w))))
    py2 = max(py1 + 1, min(h, int(round(y2 * h))))
    return img[py1:py2, px1:px2]


def rotate_image(img: np.ndarray, angle: float) -> np.ndarray:
    """Rotate image slightly around center (positive angle = counter-clockwise)."""
    if abs(angle) < 0.1:
        return img
    h, w = img.shape[:2]
    center = (w / 2.0, h / 2.0)
    mat = cv2.getRotationMatrix2D(center, angle, 1.0)
    return cv2.warpAffine(img, mat, (w, h), flags=cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)


def upscale_and_pad(img: np.ndarray, scale: float = 4.0, pad: int = 18) -> np.ndarray:
    """Upscale and pad using border replication so tiny UI crops keep clean context."""
    if scale != 1.0:
        img = cv2.resize(img, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    return cv2.copyMakeBorder(img, pad, pad, pad, pad, cv2.BORDER_REPLICATE)


def threshold_white_text(img: np.ndarray, scale: float = 4.0, pad: int = 18, thresh: int = 165) -> np.ndarray:
    """Extract bright white HUD digits onto clean white background with black ink."""
    up = cv2.resize(img, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
    gray = cv2.cvtColor(up, cv2.COLOR_BGR2GRAY)
    _, thr = cv2.threshold(gray, thresh, 255, cv2.THRESH_BINARY_INV)
    bgr = cv2.cvtColor(thr, cv2.COLOR_GRAY2BGR)
    return cv2.copyMakeBorder(bgr, pad, pad, pad, pad, cv2.BORDER_CONSTANT, value=[255, 255, 255])


class OcrEngine:
    """Lightweight RapidOCR wrapper with use_cls=False and multi-pass fallback for HUD crops."""

    def __init__(self) -> None:
        # Disable 180-deg classifier so tiny HUD digits like "403/403" are never flipped upside-down.
        self._ocr = RapidOCR(use_cls=False)

    def _run_det_rec(self, bgr: np.ndarray) -> str:
        res, _ = self._ocr(bgr, use_det=True, use_cls=False, use_rec=True)
        if not res:
            return ""
        texts = [item[1].strip() for item in res if item and len(item) >= 2 and item[1].strip()]
        return " ".join(texts)

    def _run_rec_only(self, bgr: np.ndarray) -> str:
        res, _ = self._ocr(bgr, use_det=False, use_cls=False, use_rec=True)
        if not res:
            return ""
        texts = [item[0].strip() for item in res if item and item[0].strip()]
        return " ".join(texts)

    def recognize(
        self,
        crop: np.ndarray,
        angle: float = 0.0,
        dark_bg: bool = False,
        numeric: bool = False,
        use_threshold: bool = True,
    ) -> str:
        """Run OCR on a cropped ROI with optional deskew and numeric-aware fallback."""
        if crop is None or crop.size == 0:
            return ""
        work = rotate_image(crop, angle)
        up_raw = cv2.resize(work, None, fx=4.0, fy=4.0, interpolation=cv2.INTER_CUBIC)
        up_pad = upscale_and_pad(work, scale=4.0, pad=18)

        def _accept(txt: str) -> bool:
            if not txt:
                return False
            if numeric:
                return any(ch.isdigit() for ch in txt) or "--" in txt
            return True

        attempts = [
            self._run_det_rec(up_pad),
            self._run_rec_only(up_raw),
        ]
        if dark_bg and use_threshold:
            thr_img = threshold_white_text(work, scale=4.0, pad=18, thresh=165)
            attempts.extend([self._run_det_rec(thr_img), self._run_rec_only(thr_img)])

        first_non_empty = ""
        for text in attempts:
            if text and not first_non_empty:
                first_non_empty = text
            if _accept(text):
                return text
        return first_non_empty


def parse_hp_pair(text: str) -> tuple[int | None, int | None]:
    m = re.search(r"(\d{2,4})\s*[/|\\1l]\s*(\d{2,4})", text or "")
    if m:
        return int(m.group(1)), int(m.group(2))
    nums = re.findall(r"\d{2,4}", text or "")
    if len(nums) >= 2:
        return int(nums[0]), int(nums[1])
    return None, None


def parse_hp_percent(text: str) -> float | None:
    compact = re.sub(r"\s+", "", text or "")
    m = re.search(r"(\d{1,3}(?:\.\d+)?)\s*%?", compact)
    if m:
        val = float(m.group(1))
        if 0.0 <= val <= 100.0:
            return val
    return None


def parse_level(text: str) -> int:
    m = re.search(r"(\d{1,3})", text or "")
    if m:
        lvl = int(m.group(1))
        if 1 <= lvl <= 120:
            return lvl
    return 60


def parse_energy(text: str) -> int | None:
    m = re.search(r"(\d{1,2})", text or "")
    if m:
        val = int(m.group(1))
        if 0 <= val <= 20:
            return val
    return None


def parse_energy_pair(text: str) -> tuple[int | None, int | None]:
    m = re.search(r"(\d{1,2})\s*[/|\\]\s*(\d{1,2})", text or "")
    if m:
        return int(m.group(1)), int(m.group(2))
    val = parse_energy(text)
    return val, 10 if val is not None else None


def parse_power(text: str) -> int | None:
    cleaned = (text or "").strip()
    if not cleaned or "--" in cleaned or "-" == cleaned:
        return None
    m = re.search(r"(\d{2,4})", cleaned)
    if m:
        return int(m.group(1))
    return None

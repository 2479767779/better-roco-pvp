"""Read-only image loading, saving, and Windows screen/window capture."""

from __future__ import annotations

import ctypes
from ctypes import wintypes
from pathlib import Path
from typing import Optional

import cv2
import mss
import numpy as np


def load_image(path: str | Path) -> np.ndarray:
    """Load an image from a Windows path safely (supports Unicode/Chinese characters)."""
    p = Path(path)
    if not p.exists():
        raise FileNotFoundError(f"Image not found: {p}")
    data = np.fromfile(str(p), dtype=np.uint8)
    img = cv2.imdecode(data, cv2.IMREAD_COLOR)
    if img is None:
        raise ValueError(f"Failed to decode image: {p}")
    return img


def save_image(path: str | Path, img: np.ndarray) -> None:
    """Save an image to a Windows path safely (supports Unicode/Chinese characters)."""
    p = Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    ext = p.suffix or ".jpg"
    ok, buf = cv2.imencode(ext, img)
    if not ok:
        raise ValueError(f"Failed to encode image: {p}")
    buf.tofile(str(p))


def find_window_rect(title_keywords: tuple[str, ...] = ("洛克王国", "Roco")) -> Optional[dict[str, int]]:
    """Find a visible non-minimized game window bounding rect (read-only Win32 API)."""
    if not hasattr(ctypes, "windll"):
        return None
    user32 = ctypes.windll.user32
    found: list[dict[str, int]] = []

    WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)

    def _callback(hwnd: int, _lparam: int) -> bool:
        if not user32.IsWindowVisible(hwnd) or user32.IsIconic(hwnd):
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if length <= 0:
            return True
        buf = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buf, length + 1)
        title = buf.value
        if any(kw.lower() in title.lower() for kw in title_keywords):
            rect = wintypes.RECT()
            if user32.GetWindowRect(hwnd, ctypes.byref(rect)):
                w = rect.right - rect.left
                h = rect.bottom - rect.top
                if w >= 640 and h >= 360:
                    found.append({"left": rect.left, "top": rect.top, "width": w, "height": h})
                    return False
        return True

    user32.EnumWindows(WNDENUMPROC(_callback), 0)
    return found[0] if found else None


class ScreenCapturer:
    """Pure read-only screen capturer using mss."""

    def __init__(self, title_keywords: tuple[str, ...] = ("洛克王国", "Roco")) -> None:
        self.title_keywords = title_keywords

    def grab_bgr(self) -> tuple[np.ndarray, str]:
        """Grab game window if found, otherwise grab primary monitor. Returns (BGR image, source_label)."""
        rect = find_window_rect(self.title_keywords)
        with mss.mss() as sct:
            if rect:
                monitor = rect
                source = f"window ({rect['width']}x{rect['height']})"
            else:
                mon = sct.monitors[1]
                monitor = mon
                source = f"screen ({mon['width']}x{mon['height']})"
            raw = sct.grab(monitor)
            arr = np.asarray(raw, dtype=np.uint8)
            bgr = cv2.cvtColor(arr, cv2.COLOR_BGRA2BGR)
            return bgr, source

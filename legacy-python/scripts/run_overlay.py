"""Launch the PySide6 PVP Tactical Assistant overlay."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from PySide6.QtWidgets import QApplication

from roco_pvp.ui.overlay import TacticalOverlayWindow


def main() -> int:
    parser = argparse.ArgumentParser(description="Run 《洛克王国：世界》 PVP Tactical Overlay.")
    parser.add_argument("--image", help="Optional screenshot path to preload")
    parser.add_argument("--smoke-test", action="store_true", help="Render one cycle and exit immediately")
    args = parser.parse_args()

    app = QApplication(sys.argv)
    win = TacticalOverlayWindow(initial_image=args.image)
    win.show()

    if args.smoke_test:
        app.processEvents()
        win.close()
        return 0

    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())

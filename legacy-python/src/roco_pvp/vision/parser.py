"""Parse a 16:9 《洛克王国：世界》 PVP battle screenshot into a structured BattleState."""

from __future__ import annotations

import datetime as dt
import json
from pathlib import Path
from typing import Any

import cv2
import numpy as np

from ..knowledge import KnowledgeBase
from ..models import BattleState, SkillSlotState, UnitState
from .ocr_engine import (
    OcrEngine,
    crop_norm,
    parse_energy,
    parse_energy_pair,
    parse_hp_pair,
    parse_hp_percent,
    parse_level,
    parse_power,
)

DEFAULT_ROI_CONFIG = Path(__file__).resolve().parents[3] / "config" / "rois_16_9.json"


class BattleScreenParser:
    """Reads HUD regions from a battle frame and matches names against KnowledgeBase."""

    def __init__(
        self,
        kb: KnowledgeBase,
        roi_config_path: str | Path = DEFAULT_ROI_CONFIG,
        ocr: OcrEngine | None = None,
    ) -> None:
        self.kb = kb
        self.roi_config_path = Path(roi_config_path)
        with self.roi_config_path.open("r", encoding="utf-8") as f:
            self.rois: dict[str, Any] = json.load(f)
        self.ocr = ocr or OcrEngine()

    def _read_roi(
        self,
        img: np.ndarray,
        cfg: dict[str, Any],
        dark_bg: bool = False,
        numeric: bool = False,
        use_threshold: bool = True,
    ) -> str:
        crop = crop_norm(img, cfg["box"])
        return self.ocr.recognize(
            crop,
            angle=float(cfg.get("angle", 0.0)),
            dark_bg=dark_bg,
            numeric=numeric,
            use_threshold=use_threshold,
        )

    def parse(self, img: np.ndarray) -> BattleState:
        h, w = img.shape[:2]
        raw_ocr: dict[str, Any] = {}

        # Self unit HUD
        raw_self_name = self._read_roi(img, self.rois["self_name"], dark_bg=False)
        raw_self_lvl = self._read_roi(img, self.rois["self_level"], dark_bg=True, numeric=True)
        raw_self_hp = self._read_roi(img, self.rois["self_hp"], dark_bg=True, numeric=True)
        raw_self_en_hud = self._read_roi(img, self.rois["self_energy_hud"], dark_bg=True, numeric=True)
        raw_self_en_bot = self._read_roi(img, self.rois["self_energy_bottom"], dark_bg=True, numeric=True)

        hp_cur, hp_max = parse_hp_pair(raw_self_hp)
        en_bot, en_max = parse_energy_pair(raw_self_en_bot)
        en_hud = parse_energy(raw_self_en_hud)
        energy = en_bot if en_bot is not None else en_hud

        self_unit = UnitState(
            raw_name=raw_self_name,
            name=self.kb.match_pet(raw_self_name) or raw_self_name,
            level=parse_level(raw_self_lvl),
            hp_current=hp_cur,
            hp_max=hp_max,
            hp_percent=round(hp_cur / hp_max * 100.0, 1) if (hp_cur is not None and hp_max) else None,
            energy=energy,
            energy_max=en_max or 10,
        )

        # Enemy unit HUD
        raw_enemy_name = self._read_roi(img, self.rois["enemy_name"], dark_bg=False)
        raw_enemy_lvl = self._read_roi(img, self.rois["enemy_level"], dark_bg=True, numeric=True)
        raw_enemy_hp = self._read_roi(img, self.rois["enemy_hp_pct"], dark_bg=True, numeric=True)
        raw_enemy_en = self._read_roi(img, self.rois["enemy_energy_hud"], dark_bg=True, numeric=True)

        enemy_unit = UnitState(
            raw_name=raw_enemy_name,
            name=self.kb.match_pet(raw_enemy_name) or raw_enemy_name,
            level=parse_level(raw_enemy_lvl),
            hp_percent=parse_hp_percent(raw_enemy_hp),
            energy=parse_energy(raw_enemy_en),
            energy_max=10,
        )

        raw_ocr["self"] = {
            "name": raw_self_name,
            "level": raw_self_lvl,
            "hp": raw_self_hp,
            "energy_hud": raw_self_en_hud,
            "energy_bottom": raw_self_en_bot,
        }
        raw_ocr["enemy"] = {
            "name": raw_enemy_name,
            "level": raw_enemy_lvl,
            "hp_pct": raw_enemy_hp,
            "energy_hud": raw_enemy_en,
        }

        # Self 4 skill cards
        skills: list[SkillSlotState] = []
        raw_skills: list[dict[str, str]] = []
        for sk_cfg in self.rois.get("skills", []):
            slot = int(sk_cfg["slot"])
            raw_name = self._read_roi(img, sk_cfg["name"], dark_bg=False)
            raw_cost = self._read_roi(img, sk_cfg["cost"], dark_bg=True, numeric=True)
            raw_pwr = self._read_roi(img, sk_cfg["power"], dark_bg=True, numeric=True, use_threshold=False)

            canonical_skill = self.kb.match_skill(raw_name)
            cost = parse_energy(raw_cost)
            live_power = parse_power(raw_pwr)
            if canonical_skill:
                sk_obj = self.kb.get_skill(canonical_skill)
                if sk_obj:
                    if cost is None:
                        cost = sk_obj.cost
                    if sk_obj.category in ("防御", "状态") and sk_obj.power is None:
                        live_power = None

            skills.append(
                SkillSlotState(
                    slot=slot,
                    raw_name=raw_name,
                    name=canonical_skill or raw_name,
                    cost=cost,
                    live_power=live_power,
                    raw_power=raw_pwr,
                )
            )
            raw_skills.append({"slot": str(slot), "name": raw_name, "cost": raw_cost, "power": raw_pwr})

        raw_ocr["skills"] = raw_skills

        return BattleState(
            self_unit=self_unit,
            enemy_unit=enemy_unit,
            self_skills=skills,
            frame_size=(w, h),
            timestamp=dt.datetime.now().isoformat(timespec="seconds"),
            raw_ocr=raw_ocr,
        )

    def draw_debug_overlay(self, img: np.ndarray, state: BattleState | None = None) -> np.ndarray:
        """Draw ROI boxes and OCR results onto a copy of the frame for visual calibration."""
        canvas = img.copy()
        h, w = canvas.shape[:2]

        def _draw_box(box: list[float], label: str, color: tuple[int, int, int]) -> None:
            x1, y1, x2, y2 = int(box[0] * w), int(box[1] * h), int(box[2] * w), int(box[3] * h)
            cv2.rectangle(canvas, (x1, y1), (x2, y2), color, 2)
            cv2.putText(canvas, label, (x1, max(12, y1 - 4)), cv2.FONT_HERSHEY_SIMPLEX, 0.42, color, 1, cv2.LINE_AA)

        for key in ("self_name", "self_level", "self_hp", "self_energy_hud", "self_energy_bottom"):
            _draw_box(self.rois[key]["box"], key, (0, 255, 0))
        for key in ("enemy_name", "enemy_level", "enemy_hp_pct", "enemy_energy_hud"):
            _draw_box(self.rois[key]["box"], key, (0, 165, 255))
        for sk_cfg in self.rois.get("skills", []):
            slot = sk_cfg["slot"]
            _draw_box(sk_cfg["cost"]["box"], f"s{slot}_cost", (255, 255, 0))
            _draw_box(sk_cfg["power"]["box"], f"s{slot}_pwr", (255, 180, 0))
            _draw_box(sk_cfg["name"]["box"], f"s{slot}_name", (255, 0, 255))

        return canvas

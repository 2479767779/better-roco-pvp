"""End-to-end vision OCR test against samples/pvp_sample_duck.jpg."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from roco_pvp.knowledge import KnowledgeBase
from roco_pvp.vision.capture import load_image
from roco_pvp.vision.parser import BattleScreenParser


def test_parse_sample_duck_screenshot() -> None:
    sample_path = ROOT / "samples" / "pvp_sample_duck.jpg"
    img = load_image(sample_path)
    kb = KnowledgeBase()
    parser = BattleScreenParser(kb)
    state = parser.parse(img)

    assert state.self_unit.name == "鸭吉吉"
    assert state.self_unit.level == 60
    assert state.self_unit.hp_current == 403
    assert state.self_unit.hp_max == 403
    assert state.self_unit.energy == 10

    assert state.enemy_unit.name == "鸭吉吉"
    assert state.enemy_unit.level == 60
    assert state.enemy_unit.hp_percent == 100.0
    assert state.enemy_unit.energy == 10

    by_slot = {sk.slot: sk for sk in state.self_skills}
    assert by_slot[1].name == "音波弹"
    assert by_slot[1].cost == 1
    assert by_slot[1].live_power == 112

    assert by_slot[2].name == "热身运动"
    assert by_slot[2].cost == 2
    assert by_slot[2].live_power is None

    assert by_slot[3].name == "羽翼庇护"
    assert by_slot[3].cost == 2
    assert by_slot[3].live_power is None

    assert by_slot[4].name == "快速移动"
    assert by_slot[4].cost == 1
    assert by_slot[4].live_power is None

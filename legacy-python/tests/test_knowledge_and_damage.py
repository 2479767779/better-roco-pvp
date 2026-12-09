"""Unit tests for knowledge base, 18-type chart, damage calculator, and tactical advisor."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))

from roco_pvp.advisor import TacticalAdvisor
from roco_pvp.damage import calculate_damage, estimate_stats
from roco_pvp.knowledge import KnowledgeBase
from roco_pvp.models import BattleState, SkillSlotState, UnitState


def test_type_chart_multipliers() -> None:
    kb = KnowledgeBase()
    assert len(kb.types) == 18
    assert kb.type_multiplier("光", ["幽"]) == 2.0
    assert kb.type_multiplier("幽", ["光"]) == 2.0
    assert kb.type_multiplier("火", ["草", "冰"]) == 4.0
    assert kb.type_multiplier("草", ["火", "龙"]) == 0.25
    assert kb.type_multiplier("电", ["翼", "普通"]) == 2.0


def test_fuzzy_matching() -> None:
    kb = KnowledgeBase()
    assert kb.match_pet("鸭吉吉 ♂") == "鸭吉吉"
    assert kb.match_pet("鸭古吉") == "鸭吉吉"
    assert kb.match_pet("狼王") == "恶魔狼"
    assert kb.match_skill("音波弹") == "音波弹"
    assert kb.match_skill("音皮弹") == "音波弹"
    assert kb.match_skill("羽翼庇护") == "羽翼庇护"


def test_damage_with_live_power_and_stab() -> None:
    kb = KnowledgeBase()
    duck = kb.get_pet("鸭吉吉")
    sound = kb.get_skill("音波弹")
    assert duck is not None and sound is not None

    stats = estimate_stats(duck, level=60, hp_max_override=403)
    assert stats["hp"] == 403

    dmg_base = calculate_damage(duck, duck, sound, kb=kb, attacker_stats=stats, defender_stats=stats)
    dmg_live = calculate_damage(duck, duck, sound, live_power=112, kb=kb, attacker_stats=stats, defender_stats=stats)
    assert dmg_base is not None and dmg_live is not None
    assert dmg_live.stab == 1.25
    assert dmg_live.effective_power == 112
    assert dmg_live.max_dmg > dmg_base.max_dmg


def test_advisor_mirror_duck_matchup() -> None:
    kb = KnowledgeBase()
    advisor = TacticalAdvisor(kb)
    state = BattleState(
        self_unit=UnitState(name="鸭吉吉", level=60, hp_current=403, hp_max=403, energy=10, energy_max=10),
        enemy_unit=UnitState(name="鸭吉吉", level=60, hp_percent=100.0, energy=10, energy_max=10),
        self_skills=[
            SkillSlotState(slot=1, name="音波弹", cost=1, live_power=112),
            SkillSlotState(slot=2, name="热身运动", cost=2, live_power=None),
            SkillSlotState(slot=3, name="羽翼庇护", cost=2, live_power=None),
            SkillSlotState(slot=4, name="快速移动", cost=1, live_power=None),
        ],
    )
    advice = advisor.analyze(state)
    assert advice.self_name == "鸭吉吉"
    assert advice.enemy_name == "鸭吉吉"
    assert len(advice.skill_evaluations) == 4
    assert advice.skill_evaluations[0].affordable is True
    assert len(advice.inferred_sets) >= 1

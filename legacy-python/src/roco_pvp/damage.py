"""Lv60 5-star PVP stat estimation and damage range calculator."""

from __future__ import annotations

from .knowledge import KnowledgeBase
from .models import DamageEstimate, PetData, SkillData

# Calibrated to Lv60 5-star PVP standard (matches screenshot 鸭吉吉 base_hp=129 -> max_hp=403)
STAT_GROWTH_HP_OFFSET = 110
STAT_GROWTH_OTHER_OFFSET = 42


def estimate_stats(
    pet: PetData,
    level: int = 60,
    nature_mod: dict[str, float] | None = None,
    ivs: dict[str, int] | None = None,
    hp_max_override: int | None = None,
) -> dict[str, int]:
    """Estimate Lv60 5-star PVP battle stats from base_stats, nature, and 3x10 IVs."""
    nature_mod = nature_mod or {}
    ivs = ivs or {}
    bs = pet.base_stats

    hp_iv = int(ivs.get("hp", 10))
    hp = int(((2 * bs["hp"] + hp_iv + 60) * level) / 100) + level + STAT_GROWTH_HP_OFFSET
    if hp_max_override and hp_max_override > 0:
        hp = hp_max_override

    stats: dict[str, int] = {"hp": hp}
    for key in ("atk", "matk", "def", "mdef", "spd"):
        iv = int(ivs.get(key, 10 if key in ("spd", "matk", "atk") else 0))
        raw = int(((2 * bs[key] + iv + 35) * level) / 100) + STAT_GROWTH_OTHER_OFFSET
        mult = float(nature_mod.get(key, 1.0))
        stats[key] = int(round(raw * mult))
    return stats


def estimate_speed_range(pet: PetData, level: int = 60) -> tuple[int, int]:
    """Return (min_neutral_or_0iv_spd, max_positive_nature_10iv_spd) for speed-line checks."""
    low = estimate_stats(pet, level=level, nature_mod={"spd": 0.9}, ivs={"spd": 0})["spd"]
    high = estimate_stats(pet, level=level, nature_mod={"spd": 1.1}, ivs={"spd": 10})["spd"]
    return (low, high)


def calculate_damage(
    attacker: PetData,
    defender: PetData,
    skill: SkillData,
    live_power: int | None = None,
    level: int = 60,
    kb: KnowledgeBase | None = None,
    attacker_stats: dict[str, int] | None = None,
    defender_stats: dict[str, int] | None = None,
    defender_hp_current: int | None = None,
) -> DamageEstimate | None:
    """Compute min/max damage and KO thresholds for an attacking skill."""
    effective_power = live_power if live_power is not None else skill.power
    if not effective_power or skill.category not in ("物理", "魔法"):
        return None

    atk_stats = attacker_stats or estimate_stats(attacker, level=level)
    def_stats = defender_stats or estimate_stats(defender, level=level)

    if skill.category == "物理":
        atk_val = atk_stats["atk"]
        def_val = max(1, def_stats["def"])
    else:
        atk_val = atk_stats["matk"]
        def_val = max(1, def_stats["mdef"])

    stab = 1.25 if skill.type in attacker.types else 1.0
    type_mult = kb.type_multiplier(skill.type, defender.types) if kb else 1.0

    # Standard turn-based pet RPG formula calibrated to Lv60 PVP
    base_dmg = (((2 * level / 5 + 2) * effective_power * (atk_val / def_val)) / 50) + 2
    modified = base_dmg * stab * type_mult * max(1, skill.hits)

    min_dmg = max(1, int(modified * 0.85))
    max_dmg = max(1, int(modified * 1.00))

    target_max_hp = max(1, def_stats["hp"])
    target_cur_hp = defender_hp_current if defender_hp_current is not None else target_max_hp

    return DamageEstimate(
        min_dmg=min_dmg,
        max_dmg=max_dmg,
        min_pct=round(min_dmg / target_max_hp * 100.0, 1),
        max_pct=round(max_dmg / target_max_hp * 100.0, 1),
        type_mult=type_mult,
        stab=stab,
        effective_power=int(effective_power),
        is_ko_guaranteed=min_dmg >= target_cur_hp,
        is_ko_possible=max_dmg >= target_cur_hp,
    )

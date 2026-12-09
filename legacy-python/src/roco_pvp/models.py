"""Core domain models for the Roco Kingdom: World PVP Tactical Assistant."""

from __future__ import annotations

from dataclasses import asdict, dataclass, field
from typing import Any


@dataclass
class PetData:
    id: str
    name: str
    aliases: list[str]
    types: list[str]
    base_stats: dict[str, int]
    traits: list[str] = field(default_factory=list)
    notes: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class SkillData:
    name: str
    aliases: list[str]
    type: str
    category: str  # 物理 | 魔法 | 防御 | 状态
    cost: int
    power: int | None
    priority: int = 0
    hits: int = 1
    tags: list[str] = field(default_factory=list)
    effect_summary: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class SkillSlotState:
    slot: int
    raw_name: str = ""
    name: str = ""
    cost: int | None = None
    live_power: int | None = None
    raw_power: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class UnitState:
    raw_name: str = ""
    name: str = ""
    level: int = 60
    hp_current: int | None = None
    hp_max: int | None = None
    hp_percent: float | None = None
    energy: int | None = None
    energy_max: int | None = None
    alive_count: int | None = None

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class BattleState:
    self_unit: UnitState = field(default_factory=UnitState)
    enemy_unit: UnitState = field(default_factory=UnitState)
    self_skills: list[SkillSlotState] = field(default_factory=list)
    enemy_observed_skills: list[str] = field(default_factory=list)
    frame_size: tuple[int, int] = (0, 0)
    timestamp: str = ""
    raw_ocr: dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class DamageEstimate:
    min_dmg: int
    max_dmg: int
    min_pct: float
    max_pct: float
    type_mult: float
    stab: float
    effective_power: int
    is_ko_guaranteed: bool
    is_ko_possible: bool

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class SkillEvaluation:
    slot: int
    name: str
    skill_type: str
    category: str
    cost: int
    live_power: int | None
    affordable: bool
    score: float
    type_mult: float | None = None
    damage: DamageEstimate | None = None
    reason: str = ""

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class InferredSet:
    set_name: str
    probability: float
    nature: str
    skills: list[str]
    unrevealed_skills: list[str]
    playstyle: str
    threat_note: str

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)


@dataclass
class BattleAdvice:
    self_name: str
    self_types: list[str]
    enemy_name: str
    enemy_types: list[str]
    speed_comparison: str
    self_speed_est: int
    enemy_speed_range: tuple[int, int]
    matchup_notes: list[str]
    inferred_sets: list[InferredSet]
    enemy_top_threats: list[dict[str, Any]]
    skill_evaluations: list[SkillEvaluation]
    summary: str

    def to_dict(self) -> dict[str, Any]:
        return asdict(self)

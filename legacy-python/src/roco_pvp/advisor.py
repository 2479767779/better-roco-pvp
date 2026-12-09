"""Interpretable tactical advisor and shallow matchup scoring engine."""

from __future__ import annotations

from typing import Any

from .damage import calculate_damage, estimate_speed_range, estimate_stats
from .knowledge import KnowledgeBase
from .models import (
    BattleAdvice,
    BattleState,
    InferredSet,
    PetData,
    SkillData,
    SkillEvaluation,
    SkillSlotState,
)


def _unknown_pet(name: str) -> PetData:
    return PetData(
        id="unknown",
        name=name or "未知精灵",
        aliases=[],
        types=["普通"],
        base_stats={"hp": 100, "atk": 90, "matk": 90, "def": 80, "mdef": 80, "spd": 90},
    )


def _unknown_skill(slot_state: SkillSlotState) -> SkillData:
    return SkillData(
        name=slot_state.name or slot_state.raw_name or f"技能{slot_state.slot}",
        aliases=[],
        type="普通",
        category="魔法" if slot_state.live_power else "状态",
        cost=slot_state.cost if slot_state.cost is not None else 1,
        power=slot_state.live_power,
    )


class TacticalAdvisor:
    """Computes matchup intel, speed comparison, enemy threats, and ranked skill advice."""

    def __init__(self, kb: KnowledgeBase) -> None:
        self.kb = kb

    def analyze(self, state: BattleState) -> BattleAdvice:
        self_name = state.self_unit.name or state.self_unit.raw_name or "未知我方"
        enemy_name = state.enemy_unit.name or state.enemy_unit.raw_name or "未知敌方"

        self_pet = self.kb.get_pet(self_name) or _unknown_pet(self_name)
        enemy_pet = self.kb.get_pet(enemy_name) or _unknown_pet(enemy_name)

        level = state.self_unit.level or 60
        self_stats = estimate_stats(
            self_pet,
            level=level,
            nature_mod={"spd": 1.1},
            ivs={"hp": 10, "matk": 10, "spd": 10},
            hp_max_override=state.self_unit.hp_max,
        )
        enemy_stats = estimate_stats(
            enemy_pet,
            level=state.enemy_unit.level or 60,
            ivs={"hp": 10, "matk": 10, "atk": 10, "spd": 10},
        )

        self_hp_cur = state.self_unit.hp_current or self_stats["hp"]
        enemy_hp_pct = state.enemy_unit.hp_percent if state.enemy_unit.hp_percent is not None else 100.0
        enemy_hp_cur = int(round(enemy_stats["hp"] * (enemy_hp_pct / 100.0)))

        # Speed comparison
        enemy_spd_range = estimate_speed_range(enemy_pet, level=state.enemy_unit.level or 60)
        self_spd = self_stats["spd"]
        if self_spd > enemy_spd_range[1]:
            spd_cmp = f"我方明显先手（预估 {self_spd} vs 敌方 {enemy_spd_range[0]}~{enemy_spd_range[1]}）"
        elif self_spd < enemy_spd_range[0]:
            spd_cmp = f"我方后手劣势（预估 {self_spd} vs 敌方 {enemy_spd_range[0]}~{enemy_spd_range[1]}）"
        else:
            spd_cmp = f"同速/性格博弈区（预估 {self_spd} vs 敌方 {enemy_spd_range[0]}~{enemy_spd_range[1]}）"

        # Matchup notes
        matchup_notes: list[str] = []
        for t in self_pet.types:
            m = self.kb.type_multiplier(t, enemy_pet.types)
            if m >= 2.0:
                matchup_notes.append(f"我方[{t}]本系技能 {m:g}x 克制敌方{'/'.join(enemy_pet.types)}")
            elif m <= 0.5:
                matchup_notes.append(f"我方[{t}]技能被敌方抵抗（{m:g}x）")
        for t in enemy_pet.types:
            m = self.kb.type_multiplier(t, self_pet.types)
            if m >= 2.0:
                matchup_notes.append(f"警惕：敌方[{t}]本系技能对我方 {m:g}x 克制")
        if not matchup_notes:
            matchup_notes.append("双方属性基本均势，胜负关键在速度线、能量与连击/防御博弈")

        # Enemy set inference & top threats
        inferred_sets = self.kb.infer_enemy_sets(enemy_pet.name, state.enemy_observed_skills)
        enemy_top_threats = self._compute_enemy_threats(
            enemy_pet=enemy_pet,
            self_pet=self_pet,
            enemy_stats=enemy_stats,
            self_stats=self_stats,
            self_hp_cur=self_hp_cur,
            enemy_energy=state.enemy_unit.energy,
            inferred_sets=inferred_sets,
        )

        # Evaluate our 4 skill slots
        self_energy = state.self_unit.energy if state.self_unit.energy is not None else 10
        evals: list[SkillEvaluation] = []
        for slot_state in state.self_skills:
            ev = self._evaluate_skill(
                slot_state=slot_state,
                self_pet=self_pet,
                enemy_pet=enemy_pet,
                self_stats=self_stats,
                enemy_stats=enemy_stats,
                self_hp_cur=self_hp_cur,
                enemy_hp_cur=enemy_hp_cur,
                enemy_hp_pct=enemy_hp_pct,
                self_energy=self_energy,
                enemy_energy=state.enemy_unit.energy,
                speed_tied_or_slower=(self_spd <= enemy_spd_range[1]),
                threat_ko_risk=any(t.get("is_ko_possible") for t in enemy_top_threats),
            )
            evals.append(ev)

        evals.sort(key=lambda x: -x.score)
        best = evals[0] if evals else None
        if best and best.affordable:
            summary = f"首推 [{best.slot}] {best.name}（耗能 {best.cost}）：{best.reason}"
        else:
            summary = "当前能量不足或技能未完整识别，建议蓄能或观察敌方动作。"

        return BattleAdvice(
            self_name=self_pet.name,
            self_types=list(self_pet.types),
            enemy_name=enemy_pet.name,
            enemy_types=list(enemy_pet.types),
            speed_comparison=spd_cmp,
            self_speed_est=self_spd,
            enemy_speed_range=enemy_spd_range,
            matchup_notes=matchup_notes,
            inferred_sets=inferred_sets,
            enemy_top_threats=enemy_top_threats,
            skill_evaluations=evals,
            summary=summary,
        )

    def _compute_enemy_threats(
        self,
        enemy_pet: PetData,
        self_pet: PetData,
        enemy_stats: dict[str, int],
        self_stats: dict[str, int],
        self_hp_cur: int,
        enemy_energy: int | None,
        inferred_sets: list[InferredSet],
    ) -> list[dict[str, Any]]:
        candidate_skills: list[str] = []
        for s in inferred_sets[:2]:
            for sk in s.skills:
                if sk not in candidate_skills:
                    candidate_skills.append(sk)

        threats: list[dict[str, Any]] = []
        for sk_name in candidate_skills:
            sk = self.kb.get_skill(sk_name)
            if not sk or sk.category not in ("物理", "魔法"):
                continue
            dmg = calculate_damage(
                attacker=enemy_pet,
                defender=self_pet,
                skill=sk,
                kb=self.kb,
                attacker_stats=enemy_stats,
                defender_stats=self_stats,
                defender_hp_current=self_hp_cur,
            )
            if not dmg:
                continue
            usable = True if enemy_energy is None else (sk.cost <= enemy_energy)
            threats.append(
                {
                    "skill": sk.name,
                    "type": sk.type,
                    "cost": sk.cost,
                    "usable_now": usable,
                    "min_dmg": dmg.min_dmg,
                    "max_dmg": dmg.max_dmg,
                    "min_pct": dmg.min_pct,
                    "max_pct": dmg.max_pct,
                    "type_mult": dmg.type_mult,
                    "is_ko_possible": dmg.is_ko_possible,
                }
            )
        threats.sort(key=lambda t: (not t["usable_now"], -t["max_dmg"]))
        return threats[:4]

    def _evaluate_skill(
        self,
        slot_state: SkillSlotState,
        self_pet: PetData,
        enemy_pet: PetData,
        self_stats: dict[str, int],
        enemy_stats: dict[str, int],
        self_hp_cur: int,
        enemy_hp_cur: int,
        enemy_hp_pct: float,
        self_energy: int,
        enemy_energy: int | None,
        speed_tied_or_slower: bool,
        threat_ko_risk: bool,
    ) -> SkillEvaluation:
        sk = self.kb.get_skill(slot_state.name or slot_state.raw_name) or _unknown_skill(slot_state)
        cost = slot_state.cost if slot_state.cost is not None else sk.cost
        affordable = cost <= self_energy
        live_power = slot_state.live_power if slot_state.live_power is not None else sk.power

        if not affordable:
            return SkillEvaluation(
                slot=slot_state.slot,
                name=sk.name,
                skill_type=sk.type,
                category=sk.category,
                cost=cost,
                live_power=live_power,
                affordable=False,
                score=-100.0,
                reason=f"能量不足（需要 {cost}，当前 {self_energy}）",
            )

        dmg = calculate_damage(
            attacker=self_pet,
            defender=enemy_pet,
            skill=sk,
            live_power=live_power,
            kb=self.kb,
            attacker_stats=self_stats,
            defender_stats=enemy_stats,
            defender_hp_current=enemy_hp_cur,
        )

        if dmg is not None:
            score = dmg.max_pct * 1.1 - cost * 4.0
            if dmg.is_ko_guaranteed:
                score += 120.0
                reason = f"稳定斩杀！预估 {dmg.min_dmg}~{dmg.max_dmg}（{dmg.min_pct}~{dmg.max_pct}%），倍率 {dmg.type_mult:g}x"
            elif dmg.is_ko_possible:
                score += 65.0
                reason = f"有机会高伤斩杀，预估 {dmg.min_dmg}~{dmg.max_dmg}（{dmg.min_pct}~{dmg.max_pct}%）"
            else:
                # Extra credit for ultra-efficient low-cost boosted moves (e.g., 1-cost 112 power 音波弹)
                efficiency_bonus = 15.0 if (cost <= 1 and (live_power or 0) >= 90) else 0.0
                score += efficiency_bonus
                boost_note = "，吃满低费/连击加成" if efficiency_bonus else ""
                reason = f"预估伤害 {dmg.min_dmg}~{dmg.max_dmg}（{dmg.min_pct}~{dmg.max_pct}%，{dmg.type_mult:g}x）{boost_note}"
            return SkillEvaluation(
                slot=slot_state.slot,
                name=sk.name,
                skill_type=sk.type,
                category=sk.category,
                cost=cost,
                live_power=live_power,
                affordable=True,
                score=round(score, 1),
                type_mult=dmg.type_mult,
                damage=dmg,
                reason=reason,
            )

        # Status / Defense scoring
        hp_ratio = self_hp_cur / max(1, self_stats["hp"])
        if sk.category == "防御" or "defense" in sk.tags:
            score = 38.0 + (35.0 if threat_ko_risk or hp_ratio < 0.45 else 10.0) - cost * 2.0
            reason = "先手防御拖回合/防敌方爆发" if (threat_ko_risk or hp_ratio < 0.45) else "可用于防抓先手或试探对手高费爆发"
        elif "speed_boost" in sk.tags:
            score = (62.0 if speed_tied_or_slower else 32.0) + (8.0 if enemy_hp_pct >= 70 else 0.0) - cost * 2.0
            reason = "抢先手权/同速局提速压制，应对防御还可额外提速" if speed_tied_or_slower else "我方已具备速度优势，提速优先级次于直接输出"
        elif "combo_setup" in sk.tags:
            score = (58.0 if (hp_ratio >= 0.7 and enemy_hp_pct >= 65 and self_energy >= 4) else 30.0) - cost * 2.0
            reason = "我方血量与能量充裕，叠连击提升后续低费爆发" if hp_ratio >= 0.7 else "残局或低血量下强化风险较高"
        else:
            score = 35.0 - cost * 2.0
            reason = sk.effect_summary or "功能性状态技能"

        return SkillEvaluation(
            slot=slot_state.slot,
            name=sk.name,
            skill_type=sk.type,
            category=sk.category,
            cost=cost,
            live_power=live_power,
            affordable=True,
            score=round(score, 1),
            reason=reason,
        )

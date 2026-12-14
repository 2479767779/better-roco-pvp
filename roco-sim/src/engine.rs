use crate::data::SimDatabase;
use crate::effects::{
    CompiledSkill, DebuffKind, EffectOp, MacroCategory, NegativeMark, PositiveMark, StatDiffKind,
    StatKind, TargetSide, Weather,
};
use crate::math::{
    burn_tick_damage, calculate_hit_damage, freeze_lethal_threshold, leech_tick_damage,
    poison_tick_damage, stage_multiplier, starfall_execute_damage, stat_diff_ladder_power,
    thorns_entry_damage, type_multiplier, ResistRule, PVP_LEVEL,
};
use crate::state::{Action, BattleState, Side, TurnEvent, TurnPhase};
use crate::traits::TraitEffect;
use rand::Rng;
use rand_chacha::ChaCha8Rng;

#[derive(Debug, Clone)]
pub struct SimConfig {
    pub max_turns: u32,
    pub deterministic_roll: bool,
    pub natural_energy_regen: i32,
    pub resist_rule: ResistRule,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            max_turns: 100,
            deterministic_roll: false,
            natural_energy_regen: 0,
            resist_rule: ResistRule::Multiplicative,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StepResult {
    pub events: Vec<TurnEvent>,
    pub done: bool,
    pub winner: Option<Side>,
}

#[derive(Debug, Clone, Copy)]
enum QueuedAction {
    None,
    Skill(usize),
    GatherEnergy,
    WishImpact,
}

impl QueuedAction {
    fn macro_cat(&self, db: &SimDatabase, state: &BattleState, side: Side) -> Option<MacroCategory> {
        match *self {
            QueuedAction::None => None,
            QueuedAction::GatherEnergy => Some(MacroCategory::Status),
            QueuedAction::WishImpact => Some(MacroCategory::Attack),
            QueuedAction::Skill(slot) => state.teams[side.idx()]
                .active_pet()
                .skills
                .get(slot)
                .map(|&sid| db.skills[sid].macro_cat),
        }
    }

    fn priority(&self, db: &SimDatabase, state: &BattleState, side: Side) -> i32 {
        let pet = state.teams[side.idx()].active_pet();
        let bonus = pet.next_turn_priority;
        match *self {
            QueuedAction::Skill(slot) => pet
                .skills
                .get(slot)
                .map(|&sid| db.skills[sid].priority + bonus)
                .unwrap_or(bonus),
            _ => bonus,
        }
    }

    fn counter_target(
        &self,
        db: &SimDatabase,
        state: &BattleState,
        side: Side,
    ) -> Option<MacroCategory> {
        match *self {
            QueuedAction::WishImpact => Some(MacroCategory::Status),
            QueuedAction::Skill(slot) => state.teams[side.idx()]
                .active_pet()
                .skills
                .get(slot)
                .and_then(|&sid| db.skills[sid].counter_target),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct DefenseBarrier {
    active: bool,
    dr: f64,
    endure: bool,
    absorb_heal: bool,
}

fn mark_faint(
    state: &mut BattleState,
    side: Side,
    reason: &'static str,
    events: &mut Vec<TurnEvent>,
) -> bool {
    let pet = state.teams[side.idx()].active_pet_mut();
    if !pet.alive {
        return false;
    }
    pet.hp = 0;
    pet.alive = false;
    let name = pet.name.clone();
    state.magic_left[side.idx()] = state.magic_left[side.idx()].saturating_sub(1);
    events.push(TurnEvent::Faint {
        side,
        pet_name: name,
        reason,
    });
    true
}

fn check_freeze_lethal(
    state: &mut BattleState,
    side: Side,
    events: &mut Vec<TurnEvent>,
) -> bool {
    let pet = state.teams[side.idx()].active_pet();
    if !pet.alive || pet.debuffs.freeze == 0 {
        return false;
    }
    let thresh = freeze_lethal_threshold(pet.max_hp, pet.debuffs.freeze);
    if pet.hp < thresh {
        return mark_faint(state, side, "冻结斩杀", events);
    }
    false
}

fn switch_to_slot(
    state: &mut BattleState,
    side: Side,
    target_slot: usize,
    forced: bool,
    events: &mut Vec<TurnEvent>,
) -> bool {
    let team = &mut state.teams[side.idx()];
    if target_slot >= team.pets.len()
        || target_slot == team.active
        || !team.pets[target_slot].alive
    {
        return false;
    }
    let old_idx = team.active;
    team.pets[old_idx].clear_on_switch_out();
    team.active = target_slot;
    team.pets[target_slot].revealed_to_opp = true;
    let entry_spd: i32 = team.pets[target_slot]
        .trait_effects
        .iter()
        .filter_map(|tr| match tr {
            TraitEffect::OnEntrySpeedFlat(s) => Some(*s),
            _ => None,
        })
        .sum();
    team.pets[target_slot].stages.spd_flat += entry_spd;
    let pet_name = team.pets[target_slot].name.clone();
    events.push(TurnEvent::Switch {
        side,
        pet_name: pet_name.clone(),
        forced,
    });

    // Apply entry hazards from side.marks.negative
    let thorns = team.marks.neg_stacks(NegativeMark::Thorns);
    if thorns > 0 {
        let dmg = thorns_entry_damage(team.pets[target_slot].max_hp, thorns);
        if dmg > 0 {
            team.pets[target_slot].hp = (team.pets[target_slot].hp - dmg).max(0);
            events.push(TurnEvent::HazardDamage {
                side,
                pet_name: pet_name.clone(),
                source: "棘刺印记",
                amount: dmg,
            });
        }
    }
    let soul_drain = team.marks.neg_stacks(NegativeMark::SoulDrain);
    if soul_drain > 0 {
        let p = &mut state.teams[side.idx()].pets[target_slot];
        let loss = soul_drain as i32;
        p.energy = (p.energy - loss).max(0);
        events.push(TurnEvent::HazardDamage {
            side,
            pet_name,
            source: "降灵印记",
            amount: loss,
        });
    }

    if state.teams[side.idx()].active_pet().hp <= 0 {
        mark_faint(state, side, "入场棘刺", events);
    }
    true
}

fn resolve_terminal_or_next_phase(state: &mut BattleState, cfg: &SimConfig, events: &mut Vec<TurnEvent>) {
    let p1_alive = state.teams[0].alive_count();
    let p2_alive = state.teams[1].alive_count();
    if p1_alive == 0 && p2_alive == 0 {
        state.phase = TurnPhase::Finished { winner: None };
        events.push(TurnEvent::MatchEnd { winner: None });
        return;
    }
    if p1_alive == 0 {
        state.phase = TurnPhase::Finished {
            winner: Some(Side::P2),
        };
        events.push(TurnEvent::MatchEnd {
            winner: Some(Side::P2),
        });
        return;
    }
    if p2_alive == 0 {
        state.phase = TurnPhase::Finished {
            winner: Some(Side::P1),
        };
        events.push(TurnEvent::MatchEnd {
            winner: Some(Side::P1),
        });
        return;
    }

    if state.turn >= cfg.max_turns {
        let m1 = state.magic_left[0];
        let m2 = state.magic_left[1];
        let winner = if m1 != m2 {
            Some(if m1 > m2 { Side::P1 } else { Side::P2 })
        } else {
            let hp1: f64 = state.teams[0].pets.iter().filter(|p| p.alive).map(|p| p.hp_pct()).sum();
            let hp2: f64 = state.teams[1].pets.iter().filter(|p| p.alive).map(|p| p.hp_pct()).sum();
            if (hp1 - hp2).abs() > 1e-3 {
                Some(if hp1 > hp2 { Side::P1 } else { Side::P2 })
            } else {
                None
            }
        };
        state.phase = TurnPhase::Finished { winner };
        events.push(TurnEvent::MatchEnd { winner });
        return;
    }

    let p1_needs = !state.teams[0].active_pet().alive;
    let p2_needs = !state.teams[1].active_pet().alive;
    if p1_needs || p2_needs {
        state.phase = TurnPhase::ForcedSwitch { p1_needs, p2_needs };
    } else {
        state.phase = TurnPhase::Simultaneous;
    }
}

fn apply_stat_pct(pet: &mut crate::state::PetInstance, stat: StatKind, delta: f64) {
    let apply_pair = |up: &mut f64, down: &mut f64, d: f64| {
        if d >= 0.0 {
            *up = (*up + d).min(2.0);
        } else {
            *down = (*down + (-d)).min(2.0);
        }
    };
    match stat {
        StatKind::Atk => apply_pair(&mut pet.stages.atk_up, &mut pet.stages.atk_down, delta),
        StatKind::MAtk => apply_pair(&mut pet.stages.matk_up, &mut pet.stages.matk_down, delta),
        StatKind::Def => apply_pair(&mut pet.stages.def_up, &mut pet.stages.def_down, delta),
        StatKind::MDef => apply_pair(&mut pet.stages.mdef_up, &mut pet.stages.mdef_down, delta),
        StatKind::BothAtk => {
            apply_pair(&mut pet.stages.atk_up, &mut pet.stages.atk_down, delta);
            apply_pair(&mut pet.stages.matk_up, &mut pet.stages.matk_down, delta);
        }
        StatKind::BothDef => {
            apply_pair(&mut pet.stages.def_up, &mut pet.stages.def_down, delta);
            apply_pair(&mut pet.stages.mdef_up, &mut pet.stages.mdef_down, delta);
        }
        StatKind::AtkDef => {
            apply_pair(&mut pet.stages.atk_up, &mut pet.stages.atk_down, delta);
            apply_pair(&mut pet.stages.def_up, &mut pet.stages.def_down, delta);
        }
    }
}

fn apply_debuff(pet: &mut crate::state::PetInstance, debuff: DebuffKind, stacks: u32) {
    match debuff {
        DebuffKind::Freeze => {
            if !pet.types.iter().any(|t| t == "冰") {
                pet.debuffs.freeze += stacks;
            }
        }
        DebuffKind::Poison => {
            pet.debuffs.poison += stacks;
        }
        DebuffKind::Burn => {
            if !pet.types.iter().any(|t| t == "火") {
                pet.debuffs.burn += stacks;
            }
        }
        DebuffKind::Leech => {
            if !pet.types.iter().any(|t| t == "草") {
                pet.debuffs.leech = true;
            }
        }
        DebuffKind::Cute => {
            pet.debuffs.cute += stacks;
        }
    }
}

fn apply_effect_op(
    state: &mut BattleState,
    actor: Side,
    op: &EffectOp,
    events: &mut Vec<TurnEvent>,
) {
    let resolve_side = |t: TargetSide| -> Side {
        match t {
            TargetSide::SelfSide => actor,
            TargetSide::EnemySide => actor.opponent(),
        }
    };

    match *op {
        EffectOp::StatPct {
            target,
            stat,
            delta_pct,
        } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                apply_stat_pct(pet, stat, delta_pct);
            }
        }
        EffectOp::SpeedFlat { target, delta } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                pet.stages.spd_flat += delta;
            }
        }
        EffectOp::HealPct { target, pct } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                let heal = (pet.max_hp as f64 * pct).round() as i32;
                pet.hp = (pet.hp + heal).min(pet.max_hp);
            }
        }
        EffectOp::GainEnergy { target, amount } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                pet.energy = (pet.energy + amount).clamp(0, pet.energy_max);
            }
        }
        EffectOp::StealEnergy { amount } => {
            let opp = actor.opponent();
            let stolen = {
                let ep = state.teams[opp.idx()].active_pet_mut();
                if ep.alive {
                    let take = ep.energy.min(amount);
                    ep.energy -= take;
                    take
                } else {
                    0
                }
            };
            let sp = state.teams[actor.idx()].active_pet_mut();
            if sp.alive && stolen > 0 {
                sp.energy = (sp.energy + stolen).min(sp.energy_max);
            }
        }
        EffectOp::TempCostPenalty { target, amount } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                pet.temp_cost_penalty += amount;
            }
        }
        EffectOp::AddCombo { amount } => {
            let pet = state.teams[actor.idx()].active_pet_mut();
            if pet.alive {
                pet.combo_bonus += amount;
            }
        }
        EffectOp::NextAtkPowerMult { mult } => {
            let pet = state.teams[actor.idx()].active_pet_mut();
            if pet.alive {
                pet.next_atk_power_mult = pet.next_atk_power_mult.max(mult);
            }
        }
        EffectOp::AddGlobalPowerBonus { amount } => {
            let pet = state.teams[actor.idx()].active_pet_mut();
            if pet.alive {
                pet.global_power_bonus += amount;
            }
        }
        EffectOp::NextTurnPriority { amount } => {
            let pet = state.teams[actor.idx()].active_pet_mut();
            if pet.alive {
                pet.next_turn_priority += amount;
            }
        }
        EffectOp::ApplyDebuff {
            target,
            debuff,
            stacks,
        } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                apply_debuff(pet, debuff, stacks);
            }
        }
        EffectOp::DoubleDebuff { target, debuff } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                let cur = match debuff {
                    DebuffKind::Freeze => pet.debuffs.freeze,
                    DebuffKind::Poison => pet.debuffs.poison,
                    DebuffKind::Burn => pet.debuffs.burn,
                    DebuffKind::Cute => pet.debuffs.cute,
                    DebuffKind::Leech => 0,
                };
                if cur > 0 {
                    apply_debuff(pet, debuff, cur);
                }
            }
        }
        EffectOp::ApplyPositiveMark {
            target,
            mark,
            stacks,
        } => {
            let s = resolve_side(target);
            state.teams[s.idx()].marks.add_positive(mark, stacks);
        }
        EffectOp::ApplyNegativeMark {
            target,
            mark,
            stacks,
        } => {
            let s = resolve_side(target);
            let mut final_stacks = stacks;
            if mark == NegativeMark::Starfall {
                let extra: u32 = state.teams[actor.idx()]
                    .active_pet()
                    .trait_effects
                    .iter()
                    .filter_map(|tr| match tr {
                        TraitEffect::StarfallBonusStacks(n) => Some(*n),
                        _ => None,
                    })
                    .sum();
                final_stacks += extra;
            }
            state.teams[s.idx()].marks.add_negative(mark, final_stacks);
        }
        EffectOp::DispelEnemyBuffs => {
            let opp = actor.opponent();
            let pet = state.teams[opp.idx()].active_pet_mut();
            if pet.alive {
                pet.stages.clear_positive();
            }
        }
        EffectOp::DispelAllMarks {
            both_sides,
            matk_per_stack,
            burn_per_stack,
        } => {
            let opp = actor.opponent();
            let mut removed = state.teams[opp.idx()].marks.total_stacks();
            state.teams[opp.idx()].marks.clear_all();
            if both_sides {
                removed += state.teams[actor.idx()].marks.total_stacks();
                state.teams[actor.idx()].marks.clear_all();
            }
            if removed > 0 {
                if matk_per_stack > 0.0 {
                    let p = state.teams[actor.idx()].active_pet_mut();
                    apply_stat_pct(p, StatKind::MAtk, matk_per_stack * removed as f64);
                }
                if burn_per_stack > 0 {
                    let ep = state.teams[opp.idx()].active_pet_mut();
                    apply_debuff(ep, DebuffKind::Burn, burn_per_stack * removed);
                }
            }
        }
        EffectOp::ConvertEnemyMarksToBurn { mult } => {
            let opp = actor.opponent();
            let total = state.teams[opp.idx()].marks.total_stacks();
            state.teams[opp.idx()].marks.clear_all();
            if total > 0 {
                let ep = state.teams[opp.idx()].active_pet_mut();
                apply_debuff(ep, DebuffKind::Burn, total * mult);
            }
        }
        EffectOp::SetWeather { weather } => {
            state.weather = weather;
        }
        EffectOp::BanSwitch { target, turns } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                pet.cannot_switch_turns = pet.cannot_switch_turns.max(turns);
            }
        }
        EffectOp::StunNextTurn { target } => {
            let s = resolve_side(target);
            let pet = state.teams[s.idx()].active_pet_mut();
            if pet.alive {
                pet.stunned_turns = pet.stunned_turns.max(1);
            }
        }
        EffectOp::ForceSwitchOut { target } => {
            let s = resolve_side(target);
            if state.teams[s.idx()].active_pet().alive {
                if let Some(bench_slot) = state.teams[s.idx()].first_alive_bench() {
                    switch_to_slot(state, s, bench_slot, true, events);
                }
            }
        }
    }
}

fn trigger_starfall_if_needed(
    state: &mut BattleState,
    defender: Side,
    skill_type: &str,
    damage_dealt: i32,
    events: &mut Vec<TurnEvent>,
) {
    if damage_dealt <= 0 || skill_type == "幻" {
        return;
    }
    let stacks = state.teams[defender.idx()]
        .marks
        .neg_stacks(NegativeMark::Starfall);
    if stacks == 0 {
        return;
    }
    state.teams[defender.idx()].marks.negative = None;
    let exec_dmg = starfall_execute_damage(stacks);
    if exec_dmg <= 0 {
        return;
    }
    let def_pet = state.teams[defender.idx()].active_pet_mut();
    if !def_pet.alive {
        return;
    }
    def_pet.hp = (def_pet.hp - exec_dmg).max(0);
    let hp_after = def_pet.hp;
    let name = def_pet.name.clone();
    events.push(TurnEvent::Damage {
        target: defender,
        pet_name: name,
        amount: exec_dmg,
        hp_after,
        source: format!("星陨引爆({stacks}层)"),
    });
    if hp_after == 0 {
        mark_faint(state, defender, "星陨引爆", events);
    }
}

fn compute_skill_damage(
    state: &BattleState,
    attacker: Side,
    sk: &CompiledSkill,
    slot: usize,
    counter_hit: bool,
    opp_switched: bool,
    opp_energy_before: i32,
    last_opp_attack_power: Option<i32>,
    barrier: DefenseBarrier,
    db: &SimDatabase,
    cfg: &SimConfig,
    rng: &mut ChaCha8Rng,
) -> i32 {
    let att_team = &state.teams[attacker.idx()];
    let def_side = attacker.opponent();
    let def_team = &state.teams[def_side.idx()];
    let att_pet = att_team.active_pet();
    let def_pet = def_team.active_pet();

    let mut base_pwr = if sk.counter_reflect && counter_hit {
        last_opp_attack_power.unwrap_or(80)
    } else if let Some(diff_kind) = sk.stat_diff_scaling {
        let diff = match diff_kind {
            StatDiffKind::Speed => state.effective_speed(attacker) - state.effective_speed(def_side),
            StatDiffKind::Defense => {
                let a_def = (att_pet.stats.def as f64
                    * stage_multiplier(
                        att_pet.stages.def_up,
                        att_pet.stages.def_down,
                        0.0,
                        0.0,
                    ))
                .round() as i32;
                let d_def = (def_pet.stats.def as f64
                    * stage_multiplier(
                        def_pet.stages.def_up,
                        def_pet.stages.def_down,
                        0.0,
                        0.0,
                    ))
                .round() as i32;
                a_def - d_def
            }
        };
        stat_diff_ladder_power(diff)
    } else {
        sk.power.unwrap_or(0)
    };

    if base_pwr <= 0 {
        return 0;
    }

    base_pwr += att_pet.skill_perm_power_bonus[slot];
    base_pwr += att_pet.global_power_bonus;

    if opp_switched && sk.switch_punish_power > 0 {
        base_pwr += sk.switch_punish_power;
    }
    if att_pet.energy == 0 && sk.empty_energy_bonus > 0 {
        base_pwr += sk.empty_energy_bonus;
    }

    let mut extra_mult = att_pet.next_atk_power_mult;
    if counter_hit {
        extra_mult *= sk.counter_power_mult;
    }
    if let Some((max_en, mult)) = sk.low_enemy_energy_mult {
        if opp_energy_before <= max_en {
            extra_mult *= mult;
        }
    }

    // Positive marks affecting power
    let atk_marks = att_team.marks.pos_stacks(PositiveMark::Attack) as f64;
    if atk_marks > 0.0 {
        extra_mult *= 1.0 + 0.10 * atk_marks;
    }
    let charge_marks = att_team.marks.pos_stacks(PositiveMark::Charge) as f64;
    if charge_marks > 0.0 {
        extra_mult *= 1.0 + 0.30 * charge_marks;
    }
    let wind_marks = att_team.marks.pos_stacks(PositiveMark::Wind) as f64;
    if wind_marks > 0.0 {
        extra_mult *= 1.0 + 0.20 * wind_marks;
    }

    // Attacker & defender traits
    for tr in &att_pet.trait_effects {
        match tr {
            TraitEffect::LowCostPowerBoost { max_cost, mult } if sk.cost <= *max_cost => {
                extra_mult *= *mult;
            }
            TraitEffect::TypePowerBoost { skill_type, mult } if skill_type == &sk.skill_type => {
                extra_mult *= *mult;
            }
            _ => {}
        }
    }
    let mut trait_dr = 1.0_f64;
    for tr in &def_pet.trait_effects {
        if let TraitEffect::DamageTakenMult(m) = tr {
            trait_dr *= *m;
        }
    }
    extra_mult *= trait_dr;

    let is_phys = sk.category == "物理" || (sk.counter_reflect && counter_hit);
    let (atk_stat, def_stat, stage_mult) = if is_phys {
        let atk_u = if sk.ignore_stat_mods_on_counter && counter_hit {
            att_pet.stages.atk_up
        } else {
            att_pet.stages.atk_up
        };
        let atk_d = if sk.ignore_stat_mods_on_counter && counter_hit {
            0.0
        } else {
            att_pet.stages.atk_down
        };
        let def_u = if sk.ignore_stat_mods_on_counter && counter_hit {
            0.0
        } else {
            def_pet.stages.def_up
        };
        let def_d = def_pet.stages.def_down;
        (
            att_pet.stats.atk as f64,
            def_pet.stats.def as f64,
            stage_multiplier(atk_u, atk_d, def_u, def_d),
        )
    } else {
        let atk_d = if sk.ignore_stat_mods_on_counter && counter_hit {
            0.0
        } else {
            att_pet.stages.matk_down
        };
        let def_u = if sk.ignore_stat_mods_on_counter && counter_hit {
            0.0
        } else {
            def_pet.stages.mdef_up
        };
        (
            att_pet.stats.matk as f64,
            def_pet.stats.mdef as f64,
            stage_multiplier(
                att_pet.stages.matk_up,
                atk_d,
                def_u,
                def_pet.stages.mdef_down,
            ),
        )
    };

    let mut hits = sk.base_hits.max(1);
    if counter_hit && sk.counter_hits_mult > 1 {
        hits = if sk.counter_hits_mult == 3 {
            3
        } else {
            hits * sk.counter_hits_mult
        };
    }
    if sk.is_combo_skill && att_pet.combo_bonus > 0 {
        hits += att_pet.combo_bonus;
    }

    let roll = if cfg.deterministic_roll {
        1.0
    } else {
        rng.gen_range(0.92..=1.08)
    };

    let dr = if barrier.active { barrier.dr } else { 0.0 };
    calculate_hit_damage(
        atk_stat,
        def_stat,
        base_pwr,
        &att_pet.types,
        &sk.skill_type,
        &def_pet.types,
        &db.type_chart,
        cfg.resist_rule,
        stage_mult,
        state.weather,
        extra_mult,
        dr,
        hits,
        roll,
        PVP_LEVEL,
    )
}

pub fn step(
    state: &mut BattleState,
    act_p1: Action,
    act_p2: Action,
    db: &SimDatabase,
    cfg: &SimConfig,
    rng: &mut ChaCha8Rng,
) -> StepResult {
    let mut events = Vec::new();

    match state.phase {
        TurnPhase::Finished { winner } => {
            return StepResult {
                events,
                done: true,
                winner,
            };
        }
        TurnPhase::ForcedSwitch { p1_needs, p2_needs } => {
            for (side, needs, act) in [
                (Side::P1, p1_needs, act_p1),
                (Side::P2, p2_needs, act_p2),
            ] {
                if !needs {
                    continue;
                }
                let chosen = match act {
                    Action::Switch(s) => s as usize,
                    _ => usize::MAX,
                };
                if !switch_to_slot(state, side, chosen, true, &mut events) {
                    if let Some(fb) = state.teams[side.idx()].first_alive_bench() {
                        switch_to_slot(state, side, fb, true, &mut events);
                    }
                }
            }
            resolve_terminal_or_next_phase(state, cfg, &mut events);
            let (done, winner) = match state.phase {
                TurnPhase::Finished { winner } => (true, winner),
                _ => (false, None),
            };
            return StepResult {
                events,
                done,
                winner,
            };
        }
        TurnPhase::Simultaneous => {}
    }

    // Phase 1: Turn start
    state.turn += 1;
    events.push(TurnEvent::TurnStart(state.turn));

    let mut switched_this_turn = [false; 2];
    let mut queued = [QueuedAction::None; 2];
    let mut barriers = [DefenseBarrier::default(); 2];
    let mut used_defense_this_turn = [false; 2];
    let mut interrupted = [false; 2];

    // Phase 2:主动换人 & 入场结算 & 迅捷技能触发
    for (side, act) in [(Side::P1, act_p1), (Side::P2, act_p2)] {
        let s_idx = side.idx();
        let legal = state.legal_actions(side, db);
        let safe_act = if legal[act.to_index()] {
            act
        } else {
            // Fallback to first legal action
            let fb_idx = legal.iter().position(|&v| v).unwrap_or(10);
            Action::from_index(fb_idx).unwrap_or(Action::GatherEnergy)
        };

        match safe_act {
            Action::Switch(slot) => {
                if switch_to_slot(state, side, slot as usize, false, &mut events) {
                    switched_this_turn[s_idx] = true;
                    let pet = state.teams[s_idx].active_pet();
                    if pet.alive {
                        // Check Swift skill on switched-in pet
                        let mut swift_slot = None;
                        for (sk_slot, &sid) in pet.skills.iter().enumerate() {
                            if db.skills[sid].is_swift
                                && pet.energy >= state.effective_skill_cost(side, sk_slot, db)
                            {
                                swift_slot = Some(sk_slot);
                                break;
                            }
                        }
                        if let Some(sk_slot) = swift_slot {
                            let pet_name = pet.name.clone();
                            let sk_name = db.skills[pet.skills[sk_slot]].name.clone();
                            events.push(TurnEvent::SwiftTrigger {
                                side,
                                pet_name,
                                skill_name: sk_name,
                            });
                            queued[s_idx] = QueuedAction::Skill(sk_slot);
                        }
                    }
                }
            }
            Action::UseSkill(slot) => queued[s_idx] = QueuedAction::Skill(slot as usize),
            Action::GatherEnergy => queued[s_idx] = QueuedAction::GatherEnergy,
            Action::WishImpact => queued[s_idx] = QueuedAction::WishImpact,
            Action::NoOp => queued[s_idx] = QueuedAction::None,
        }
    }

    // Phase 3: 出手顺序判定（应对优先 -> 优先级 -> 速度）
    let cat0 = queued[0].macro_cat(db, state, Side::P1);
    let cat1 = queued[1].macro_cat(db, state, Side::P2);
    let ct0 = queued[0].counter_target(db, state, Side::P1);
    let ct1 = queued[1].counter_target(db, state, Side::P2);

    let counter_hit = [
        ct0.is_some() && ct0 == cat1,
        ct1.is_some() && ct1 == cat0,
    ];

    let order: [Side; 2] = if counter_hit[0] && !counter_hit[1] {
        [Side::P1, Side::P2]
    } else if counter_hit[1] && !counter_hit[0] {
        [Side::P2, Side::P1]
    } else {
        let p0 = queued[0].priority(db, state, Side::P1);
        let p1 = queued[1].priority(db, state, Side::P2);
        if p0 != p1 {
            if p0 > p1 {
                [Side::P1, Side::P2]
            } else {
                [Side::P2, Side::P1]
            }
        } else {
            let s0 = state.effective_speed(Side::P1);
            let s1 = state.effective_speed(Side::P2);
            if s0 > s1 {
                [Side::P1, Side::P2]
            } else if s1 > s0 {
                [Side::P2, Side::P1]
            } else if cfg.deterministic_roll || rng.gen_bool(0.5) {
                [Side::P1, Side::P2]
            } else {
                [Side::P2, Side::P1]
            }
        }
    };

    // Snapshot opponent energies before move execution (used by 穿膛 etc.)
    let energy_snapshot = [
        state.teams[0].active_pet().energy,
        state.teams[1].active_pet().energy,
    ];
    let queued_attack_power: [Option<i32>; 2] = [0, 1].map(|idx| match queued[idx] {
        QueuedAction::Skill(slot) => state.teams[idx]
            .active_pet()
            .skills
            .get(slot)
            .and_then(|&sid| {
                let s = &db.skills[sid];
                if s.macro_cat == MacroCategory::Attack {
                    s.power
                } else {
                    None
                }
            }),
        QueuedAction::WishImpact => Some(80),
        _ => None,
    });

    // Phase 4 & 4.1 / Phase 5 & 5.1: Execute actions in order
    for actor in order {
        let a_idx = actor.idx();
        let opp = actor.opponent();
        let o_idx = opp.idx();

        if !state.teams[a_idx].active_pet().alive || !state.teams[o_idx].active_pet().alive {
            break;
        }
        if interrupted[a_idx] {
            let name = state.teams[a_idx].active_pet().name.clone();
            events.push(TurnEvent::Interrupted {
                side: actor,
                pet_name: name,
            });
            continue;
        }
        if state.teams[a_idx].active_pet().stunned_turns > 0 {
            let name = state.teams[a_idx].active_pet().name.clone();
            events.push(TurnEvent::Interrupted {
                side: actor,
                pet_name: name,
            });
            continue;
        }

        let act = queued[a_idx];
        let is_counter = counter_hit[a_idx];

        match act {
            QueuedAction::None => {}
            QueuedAction::GatherEnergy => {
                let p = state.teams[a_idx].active_pet_mut();
                p.energy = (p.energy + 5).min(p.energy_max);
                let new_en = p.energy;
                let name = p.name.clone();
                events.push(TurnEvent::GatherEnergy {
                    side: actor,
                    pet_name: name,
                    new_energy: new_en,
                });
            }
            QueuedAction::WishImpact => {
                let (pet_name, bloodline, atk_stat, matk_stat, def_stat, mdef_stat, att_types) = {
                    let t = &mut state.teams[a_idx];
                    t.wish_uses_left = t.wish_uses_left.saturating_sub(1);
                    t.wish_cd = 3;
                    let p = t.active_pet_mut();
                    p.energy = (p.energy - 2).max(0);
                    (
                        p.name.clone(),
                        p.bloodline_type.clone(),
                        p.stats.atk as f64,
                        p.stats.matk as f64,
                        p.stats.def as f64,
                        p.stats.mdef as f64,
                        p.types.clone(),
                    )
                };
                events.push(TurnEvent::WishImpact {
                    side: actor,
                    pet_name,
                    skill_type: bloodline.clone(),
                    countered: is_counter,
                });

                let def_pet = state.teams[o_idx].active_pet();
                let att_pet = state.teams[a_idx].active_pet();
                let use_phys = atk_stat >= matk_stat;
                let (a_s, d_s, st_mult) = if use_phys {
                    (
                        atk_stat,
                        def_pet.stats.def as f64,
                        stage_multiplier(
                            att_pet.stages.atk_up,
                            att_pet.stages.atk_down,
                            def_pet.stages.def_up,
                            def_pet.stages.def_down,
                        ),
                    )
                } else {
                    (
                        matk_stat,
                        def_pet.stats.mdef as f64,
                        stage_multiplier(
                            att_pet.stages.matk_up,
                            att_pet.stages.matk_down,
                            def_pet.stages.mdef_up,
                            def_pet.stages.mdef_down,
                        ),
                    )
                };
                let _ = (def_stat, mdef_stat);
                let mult = if is_counter { 1.5 } else { 1.0 };
                let roll = if cfg.deterministic_roll {
                    1.0
                } else {
                    rng.gen_range(0.92..=1.08)
                };
                let bar = barriers[o_idx];
                let dmg = calculate_hit_damage(
                    a_s,
                    d_s,
                    80,
                    &att_types,
                    &bloodline,
                    &def_pet.types,
                    &db.type_chart,
                    cfg.resist_rule,
                    st_mult,
                    state.weather,
                    mult,
                    if bar.active { bar.dr } else { 0.0 },
                    1,
                    roll,
                    PVP_LEVEL,
                );
                if dmg > 0 {
                    let ep = state.teams[o_idx].active_pet_mut();
                    ep.hp = (ep.hp - dmg).max(0);
                    let hp_after = ep.hp;
                    let ename = ep.name.clone();
                    events.push(TurnEvent::Damage {
                        target: opp,
                        pet_name: ename,
                        amount: dmg,
                        hp_after,
                        source: "愿力冲击".to_string(),
                    });
                    if hp_after == 0 {
                        mark_faint(state, opp, "愿力冲击", &mut events);
                    } else {
                        trigger_starfall_if_needed(state, opp, &bloodline, dmg, &mut events);
                    }
                }
            }
            QueuedAction::Skill(slot) => {
                let sid = match state.teams[a_idx].active_pet().skills.get(slot).copied() {
                    Some(id) => id,
                    None => continue,
                };
                let sk = &db.skills[sid];
                let cost = state.effective_skill_cost(actor, slot, db);
                let actor_name = {
                    let p = state.teams[a_idx].active_pet_mut();
                    p.energy = (p.energy - cost).max(0);
                    if slot < 4 {
                        p.revealed_skills[slot] = true;
                    }
                    p.name.clone()
                };
                events.push(TurnEvent::UseSkill {
                    side: actor,
                    pet_name: actor_name,
                    skill_name: sk.name.clone(),
                    countered: is_counter,
                });

                if is_counter && sk.counter_interrupt {
                    interrupted[o_idx] = true;
                }

                if sk.macro_cat == MacroCategory::Defense {
                    used_defense_this_turn[a_idx] = true;
                    barriers[a_idx] = DefenseBarrier {
                        active: true,
                        dr: sk.damage_reduction,
                        endure: is_counter && sk.endure_on_counter,
                        absorb_heal: is_counter && sk.absorb_heal_on_counter,
                    };
                }

                if sk.macro_cat == MacroCategory::Attack || (sk.counter_reflect && is_counter) {
                    let bar = barriers[o_idx];
                    let raw_dmg = compute_skill_damage(
                        state,
                        actor,
                        sk,
                        slot,
                        is_counter,
                        switched_this_turn[o_idx],
                        energy_snapshot[o_idx],
                        queued_attack_power[o_idx],
                        bar,
                        db,
                        cfg,
                        rng,
                    );

                    // Consume one-shot next_atk_power_mult
                    state.teams[a_idx].active_pet_mut().next_atk_power_mult = 1.0;

                    if bar.active && bar.absorb_heal {
                        // 无畏之心: 100% DR + convert unmitigated damage estimate to heal
                        let unmitigated = compute_skill_damage(
                            state,
                            actor,
                            sk,
                            slot,
                            is_counter,
                            switched_this_turn[o_idx],
                            energy_snapshot[o_idx],
                            queued_attack_power[o_idx],
                            DefenseBarrier::default(),
                            db,
                            cfg,
                            rng,
                        );
                        let ep = state.teams[o_idx].active_pet_mut();
                        ep.hp = (ep.hp + unmitigated).min(ep.max_hp);
                    } else if raw_dmg > 0 {
                        let ep = state.teams[o_idx].active_pet_mut();
                        let mut new_hp = (ep.hp - raw_dmg).max(0);
                        if bar.active && bar.endure && new_hp == 0 {
                            new_hp = 1;
                        }
                        let actual_dmg = ep.hp - new_hp;
                        ep.hp = new_hp;
                        let ename = ep.name.clone();
                        events.push(TurnEvent::Damage {
                            target: opp,
                            pet_name: ename,
                            amount: actual_dmg,
                            hp_after: new_hp,
                            source: sk.name.clone(),
                        });
                        if new_hp == 0 {
                            mark_faint(state, opp, "技能击倒", &mut events);
                        } else {
                            trigger_starfall_if_needed(
                                state,
                                opp,
                                &sk.skill_type,
                                actual_dmg,
                                &mut events,
                            );
                        }

                        // Super-effective trait triggers (e.g. 最好的伙伴)
                        let def_types = state.teams[o_idx].active_pet().types.clone();
                        let t_mult = type_multiplier(
                            &db.type_chart,
                            &sk.skill_type,
                            &def_types,
                            cfg.resist_rule,
                        );
                        if t_mult >= 2.0 {
                            let att_p = state.teams[a_idx].active_pet_mut();
                            if att_p.alive {
                                let traits_copy = att_p.trait_effects.clone();
                                for tr in traits_copy {
                                    if let TraitEffect::SuperEffectiveBoost {
                                        stat_pct,
                                        energy_gain,
                                    } = tr
                                    {
                                        apply_stat_pct(att_p, StatKind::BothAtk, stat_pct);
                                        apply_stat_pct(att_p, StatKind::BothDef, stat_pct);
                                        att_p.stages.spd_pct =
                                            (att_p.stages.spd_pct + stat_pct).min(1.0);
                                        att_p.energy =
                                            (att_p.energy + energy_gain).min(att_p.energy_max);
                                    }
                                }
                            }
                        }
                    }
                }

                // Apply base & counter effects (only if target & self status allow; base still fires unless replaced)
                let opp_active_before = state.teams[o_idx].active;
                if !(is_counter && sk.counter_replaces_base) {
                    for op in &sk.base_effects {
                        apply_effect_op(state, actor, op, &mut events);
                    }
                }
                if is_counter {
                    for op in &sk.counter_effects {
                        apply_effect_op(state, actor, op, &mut events);
                    }
                }
                if state.teams[o_idx].active != opp_active_before {
                    interrupted[o_idx] = true;
                }

                // Permanent skill scaling
                if sk.permanent_power_inc != 0 && slot < 4 {
                    state.teams[a_idx].active_pet_mut().skill_perm_power_bonus[slot] +=
                        sk.permanent_power_inc;
                }
                if sk.permanent_cost_delta != 0 && slot < 4 {
                    state.teams[a_idx].active_pet_mut().skill_perm_cost_delta[slot] +=
                        sk.permanent_cost_delta;
                }
            }
        }

        // Phase 4.1 / 5.1: Immediate Freeze Lethal Check on both sides
        check_freeze_lethal(state, opp, &mut events);
        check_freeze_lethal(state, actor, &mut events);

        if !state.teams[0].active_pet().alive || !state.teams[1].active_pet().alive {
            break;
        }
    }

    // Phase 6: End-of-turn Weather & DoT settlement
    if state.weather == Weather::Blizzard {
        for side in [Side::P1, Side::P2] {
            let p = state.teams[side.idx()].active_pet_mut();
            if p.alive {
                apply_debuff(p, DebuffKind::Freeze, 2);
            }
        }
    }

    for side in [Side::P1, Side::P2] {
        let s_idx = side.idx();
        if !state.teams[s_idx].active_pet().alive {
            continue;
        }
        // Burn
        let burn_stacks = state.teams[s_idx].active_pet().debuffs.burn;
        if burn_stacks > 0 {
            let max_hp = state.teams[s_idx].active_pet().max_hp;
            let dmg = burn_tick_damage(max_hp, burn_stacks);
            if dmg > 0 {
                let p = state.teams[s_idx].active_pet_mut();
                p.hp = (p.hp - dmg).max(0);
                p.debuffs.burn /= 2;
                let name = p.name.clone();
                events.push(TurnEvent::DotTick {
                    side,
                    pet_name: name,
                    kind: "灼烧",
                    amount: dmg,
                });
                if p.hp == 0 {
                    mark_faint(state, side, "灼烧", &mut events);
                    continue;
                }
            }
        }

        // Poison (debuff + PoisonMark)
        let poison_stacks = state.teams[s_idx].active_pet().debuffs.poison
            + state.teams[s_idx].marks.neg_stacks(NegativeMark::PoisonMark);
        if poison_stacks > 0 {
            let max_hp = state.teams[s_idx].active_pet().max_hp;
            let dmg = poison_tick_damage(max_hp, poison_stacks);
            if dmg > 0 {
                let p = state.teams[s_idx].active_pet_mut();
                p.hp = (p.hp - dmg).max(0);
                let name = p.name.clone();
                events.push(TurnEvent::DotTick {
                    side,
                    pet_name: name,
                    kind: "中毒",
                    amount: dmg,
                });
                if p.hp == 0 {
                    mark_faint(state, side, "中毒", &mut events);
                    continue;
                }
            }
        }

        // Leech
        if state.teams[s_idx].active_pet().debuffs.leech {
            let max_hp = state.teams[s_idx].active_pet().max_hp;
            let dmg = leech_tick_damage(max_hp);
            if dmg > 0 {
                let p = state.teams[s_idx].active_pet_mut();
                let actual = dmg.min(p.hp);
                p.hp = (p.hp - actual).max(0);
                let name = p.name.clone();
                events.push(TurnEvent::DotTick {
                    side,
                    pet_name: name,
                    kind: "寄生",
                    amount: actual,
                });
                let opp_p = state.teams[side.opponent().idx()].active_pet_mut();
                if opp_p.alive {
                    opp_p.hp = (opp_p.hp + actual).min(opp_p.max_hp);
                }
                if state.teams[s_idx].active_pet().hp == 0 {
                    mark_faint(state, side, "寄生", &mut events);
                    continue;
                }
            }
        }

        check_freeze_lethal(state, side, &mut events);
    }

    // Phase 7: Field Marks, Natural Energy Regen, Cooldowns, State Transition
    for side in [Side::P1, Side::P2] {
        let s_idx = side.idx();
        let photo = state.teams[s_idx]
            .marks
            .pos_stacks(PositiveMark::Photosynthesis) as i32;
        let t = &mut state.teams[s_idx];
        t.wish_cd = t.wish_cd.saturating_sub(1);
        let pet = t.active_pet_mut();
        if pet.alive {
            if photo > 0 || cfg.natural_energy_regen > 0 {
                pet.energy = (pet.energy + photo + cfg.natural_energy_regen).min(pet.energy_max);
            }
            let tr_copy = pet.trait_effects.clone();
            for tr in tr_copy {
                match tr {
                    TraitEffect::EndTurnHealPct(pct) => {
                        let heal = (pet.max_hp as f64 * pct).round() as i32;
                        pet.hp = (pet.hp + heal).min(pet.max_hp);
                    }
                    TraitEffect::EndTurnEnergy(en) => {
                        pet.energy = (pet.energy + en).clamp(0, pet.energy_max);
                    }
                    _ => {}
                }
            }
            pet.defense_on_cd = used_defense_this_turn[s_idx];
            pet.cannot_switch_turns = pet.cannot_switch_turns.saturating_sub(1);
            pet.stunned_turns = pet.stunned_turns.saturating_sub(1);
            pet.temp_cost_penalty = 0;
            pet.next_turn_priority = 0;
        }
    }

    resolve_terminal_or_next_phase(state, cfg, &mut events);
    let (done, winner) = match state.phase {
        TurnPhase::Finished { winner } => (true, winner),
        _ => (false, None),
    };

    StepResult {
        events,
        done,
        winner,
    }
}

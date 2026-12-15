use crate::data::{SimDatabase, TeamSlotSpec};
use crate::effects::{MacroCategory, NegativeMark, PositiveMark, Weather};
use crate::math::{
    calculate_hit_damage, compute_stats, type_multiplier, CombatStats, ResistRule, PVP_LEVEL,
};
use crate::traits::{compile_traits, TraitEffect};
use serde::{Deserialize, Serialize};

pub const NUM_ACTIONS: usize = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    P1 = 0,
    P2 = 1,
}

impl Side {
    #[inline]
    pub fn idx(self) -> usize {
        self as usize
    }

    #[inline]
    pub fn opponent(self) -> Side {
        match self {
            Side::P1 => Side::P2,
            Side::P2 => Side::P1,
        }
    }

    #[inline]
    pub fn label(self) -> &'static str {
        match self {
            Side::P1 => "P1",
            Side::P2 => "P2",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    UseSkill(u8),
    Switch(u8),
    GatherEnergy,
    WishImpact,
    NoOp,
}

impl Action {
    pub fn to_index(self) -> usize {
        match self {
            Action::UseSkill(s) => (s as usize).min(3),
            Action::Switch(s) => 4 + (s as usize).min(5),
            Action::GatherEnergy => 10,
            Action::WishImpact => 11,
            Action::NoOp => 12,
        }
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        match idx {
            0..=3 => Some(Action::UseSkill(idx as u8)),
            4..=9 => Some(Action::Switch((idx - 4) as u8)),
            10 => Some(Action::GatherEnergy),
            11 => Some(Action::WishImpact),
            12 => Some(Action::NoOp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnPhase {
    Simultaneous,
    ForcedSwitch { p1_needs: bool, p2_needs: bool },
    Finished { winner: Option<Side> },
}

#[derive(Debug, Clone, Default)]
pub struct FieldMarks {
    pub positive: Option<(PositiveMark, u32)>,
    pub negative: Option<(NegativeMark, u32)>,
}

impl FieldMarks {
    pub fn add_positive(&mut self, mark: PositiveMark, stacks: u32) {
        if stacks == 0 {
            return;
        }
        match &mut self.positive {
            Some((m, cur)) if *m == mark => *cur += stacks,
            _ => self.positive = Some((mark, stacks)),
        }
    }

    pub fn add_negative(&mut self, mark: NegativeMark, stacks: u32) {
        if stacks == 0 {
            return;
        }
        match &mut self.negative {
            Some((m, cur)) if *m == mark => *cur += stacks,
            _ => self.negative = Some((mark, stacks)),
        }
    }

    pub fn pos_stacks(&self, mark: PositiveMark) -> u32 {
        match self.positive {
            Some((m, s)) if m == mark => s,
            _ => 0,
        }
    }

    pub fn neg_stacks(&self, mark: NegativeMark) -> u32 {
        match self.negative {
            Some((m, s)) if m == mark => s,
            _ => 0,
        }
    }

    pub fn total_stacks(&self) -> u32 {
        self.positive.map(|(_, s)| s).unwrap_or(0) + self.negative.map(|(_, s)| s).unwrap_or(0)
    }

    pub fn clear_all(&mut self) {
        self.positive = None;
        self.negative = None;
    }
}

#[derive(Debug, Clone, Default)]
pub struct StatStages {
    pub atk_up: f64,
    pub atk_down: f64,
    pub matk_up: f64,
    pub matk_down: f64,
    pub def_up: f64,
    pub def_down: f64,
    pub mdef_up: f64,
    pub mdef_down: f64,
    pub spd_flat: i32,
    pub spd_pct: f64,
}

impl StatStages {
    pub fn clear_positive(&mut self) {
        self.atk_up = 0.0;
        self.matk_up = 0.0;
        self.def_up = 0.0;
        self.mdef_up = 0.0;
        if self.spd_flat > 0 {
            self.spd_flat = 0;
        }
        if self.spd_pct > 0.0 {
            self.spd_pct = 0.0;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PetDebuffs {
    pub freeze: u32,
    pub poison: u32,
    pub burn: u32,
    pub leech: bool,
    pub cute: u32,
}

impl PetDebuffs {
    pub fn clear_on_switch(&mut self) {
        self.freeze = 0;
        self.poison = 0;
        self.burn = 0;
        self.leech = false;
        // Cute persists across switches per game rules
    }
}

#[derive(Debug, Clone)]
pub struct PetInstance {
    pub species_id: usize,
    pub name: String,
    pub types: Vec<String>,
    pub bloodline_type: String,
    pub stats: CombatStats,
    pub hp: i32,
    pub max_hp: i32,
    pub alive: bool,
    pub energy: i32,
    pub energy_max: i32,
    pub skills: Vec<usize>,
    pub skill_perm_power_bonus: [i32; 4],
    pub skill_perm_cost_delta: [i32; 4],
    pub stages: StatStages,
    pub debuffs: PetDebuffs,
    pub combo_bonus: i32,
    pub global_power_bonus: i32,
    pub next_atk_power_mult: f64,
    pub next_turn_priority: i32,
    pub defense_on_cd: bool,
    pub cannot_switch_turns: u8,
    pub stunned_turns: u8,
    pub temp_cost_penalty: i32,
    pub revealed_to_opp: bool,
    pub revealed_skills: [bool; 4],
    pub trait_effects: Vec<TraitEffect>,
}

impl PetInstance {
    pub fn clear_on_switch_out(&mut self) {
        self.stages = StatStages::default();
        self.debuffs.clear_on_switch();
        self.combo_bonus = 0;
        self.global_power_bonus = 0;
        self.next_atk_power_mult = 1.0;
        self.next_turn_priority = 0;
        self.defense_on_cd = false;
        self.cannot_switch_turns = 0;
        self.stunned_turns = 0;
        self.temp_cost_penalty = 0;
    }

    pub fn hp_pct(&self) -> f64 {
        if self.max_hp <= 0 {
            0.0
        } else {
            (self.hp.max(0) as f64 / self.max_hp as f64) * 100.0
        }
    }
}

#[derive(Debug, Clone)]
pub struct TeamState {
    pub pets: Vec<PetInstance>,
    pub active: usize,
    pub marks: FieldMarks,
    pub wish_uses_left: u8,
    pub wish_cd: u8,
    pub has_boss_bloodline: bool,
}

impl TeamState {
    pub fn active_pet(&self) -> &PetInstance {
        &self.pets[self.active]
    }

    pub fn active_pet_mut(&mut self) -> &mut PetInstance {
        &mut self.pets[self.active]
    }

    pub fn alive_count(&self) -> usize {
        self.pets.iter().filter(|p| p.alive).count()
    }

    pub fn first_alive_bench(&self) -> Option<usize> {
        self.pets
            .iter()
            .enumerate()
            .find(|(idx, p)| *idx != self.active && p.alive)
            .map(|(idx, _)| idx)
    }
}

#[derive(Debug, Clone)]
pub enum TurnEvent {
    TurnStart(u32),
    Switch {
        side: Side,
        pet_name: String,
        forced: bool,
    },
    HazardDamage {
        side: Side,
        pet_name: String,
        source: &'static str,
        amount: i32,
    },
    SwiftTrigger {
        side: Side,
        pet_name: String,
        skill_name: String,
    },
    UseSkill {
        side: Side,
        pet_name: String,
        skill_name: String,
        countered: bool,
    },
    GatherEnergy {
        side: Side,
        pet_name: String,
        new_energy: i32,
    },
    WishImpact {
        side: Side,
        pet_name: String,
        skill_type: String,
        countered: bool,
    },
    Damage {
        target: Side,
        pet_name: String,
        amount: i32,
        hp_after: i32,
        source: String,
    },
    Interrupted {
        side: Side,
        pet_name: String,
    },
    DotTick {
        side: Side,
        pet_name: String,
        kind: &'static str,
        amount: i32,
    },
    Faint {
        side: Side,
        pet_name: String,
        reason: &'static str,
    },
    MatchEnd {
        winner: Option<Side>,
    },
}

#[derive(Debug, Clone)]
pub struct BattleState {
    pub turn: u32,
    pub phase: TurnPhase,
    pub weather: Weather,
    pub teams: [TeamState; 2],
    pub magic_left: [u8; 2],
}

fn build_team_state(db: &SimDatabase, specs: &[TeamSlotSpec]) -> Result<TeamState, String> {
    if specs.is_empty() || specs.len() > 6 {
        return Err(format!("Team size must be 1..=6, got {}", specs.len()));
    }
    let mut pets = Vec::with_capacity(specs.len());
    for spec in specs {
        let &pid = db
            .pet_by_name
            .get(&spec.pet_name)
            .ok_or_else(|| format!("Unknown pet in team spec: {}", spec.pet_name))?;
        let sp = &db.pets[pid];
        let stats = compute_stats(&sp.base_stats, PVP_LEVEL, &spec.nature, &spec.ivs);
        let mut skill_ids = Vec::with_capacity(4);
        for sname in spec.skills.iter().take(4) {
            let &sid = db
                .skill_by_name
                .get(sname)
                .ok_or_else(|| format!("Unknown skill in team spec: {sname}"))?;
            skill_ids.push(sid);
        }
        let bloodline = if spec.bloodline.trim().is_empty() {
            sp.types.first().cloned().unwrap_or_else(|| "普通".into())
        } else {
            spec.bloodline.clone()
        };
        pets.push(PetInstance {
            species_id: pid,
            name: sp.name.clone(),
            types: sp.types.clone(),
            bloodline_type: bloodline,
            stats,
            hp: stats.hp,
            max_hp: stats.hp,
            alive: true,
            energy: 10,
            energy_max: 10,
            skills: skill_ids,
            skill_perm_power_bonus: [0; 4],
            skill_perm_cost_delta: [0; 4],
            stages: StatStages::default(),
            debuffs: PetDebuffs::default(),
            combo_bonus: 0,
            global_power_bonus: 0,
            next_atk_power_mult: 1.0,
            next_turn_priority: 0,
            defense_on_cd: false,
            cannot_switch_turns: 0,
            stunned_turns: 0,
            temp_cost_penalty: 0,
            revealed_to_opp: false,
            revealed_skills: [false; 4],
            trait_effects: compile_traits(&sp.traits),
        });
    }
    pets[0].revealed_to_opp = true;
    for tr in &pets[0].trait_effects.clone() {
        if let TraitEffect::OnEntrySpeedFlat(spd) = tr {
            pets[0].stages.spd_flat += *spd;
        }
    }
    Ok(TeamState {
        pets,
        active: 0,
        marks: FieldMarks::default(),
        wish_uses_left: 2,
        wish_cd: 0,
        has_boss_bloodline: false,
    })
}

fn apply_team_magic(
    db: &SimDatabase,
    specs: &[TeamSlotSpec],
    team: &mut TeamState,
    magic: &str,
) {
    let boss_idx = team
        .pets
        .iter()
        .position(|p| SimDatabase::can_use_evolution_power(&p.name));

    if magic.trim() == "进化之力" {
        if let Some(idx) = boss_idx {
            team.has_boss_bloodline = true;
            team.wish_uses_left = 0;

            let boss_name_opt = SimDatabase::boss_evolved_form_name(&team.pets[idx].name);
            let boss_species_opt = boss_name_opt
                .and_then(|bn| db.pet_id(bn).or_else(|| {
                    if bn == "迷嶂布莱克" {
                        db.pet_id("迷障布莱克")
                    } else {
                        None
                    }
                }))
                .map(|id| &db.pets[id])
                .filter(|sp| !SimDatabase::is_placeholder_stats(&sp.base_stats));

            let pet = &mut team.pets[idx];
            let old_total = pet.stats.hp + pet.stats.atk + pet.stats.matk + pet.stats.def + pet.stats.mdef + pet.stats.spd;
            if let Some(boss_sp) = boss_species_opt {
                let nat = specs.get(idx).map(|s| s.nature.as_str()).unwrap_or("平衡");
                let empty_ivs: Vec<String> = Vec::new();
                let ivs = specs.get(idx).map(|s| &s.ivs).unwrap_or(&empty_ivs);
                let boss_stats = compute_stats(&boss_sp.base_stats, PVP_LEVEL, nat, ivs);
                pet.stats.hp = pet.stats.hp.max(boss_stats.hp);
                pet.stats.atk = pet.stats.atk.max(boss_stats.atk);
                pet.stats.matk = pet.stats.matk.max(boss_stats.matk);
                pet.stats.def = pet.stats.def.max(boss_stats.def);
                pet.stats.mdef = pet.stats.mdef.max(boss_stats.mdef);
                pet.stats.spd = pet.stats.spd.max(boss_stats.spd);
                let new_total = pet.stats.hp + pet.stats.atk + pet.stats.matk + pet.stats.def + pet.stats.mdef + pet.stats.spd;
                if new_total * 100 < old_total * 105 {
                    pet.stats.hp = (pet.stats.hp * 110) / 100;
                    pet.stats.atk = (pet.stats.atk * 108) / 100;
                    pet.stats.matk = (pet.stats.matk * 108) / 100;
                }
                for tr in compile_traits(&boss_sp.traits) {
                    if !pet.trait_effects.contains(&tr) {
                        pet.trait_effects.push(tr);
                    }
                }
            } else {
                pet.stats.hp = (pet.stats.hp * 112) / 100;
                pet.stats.atk = (pet.stats.atk * 110) / 100;
                pet.stats.matk = (pet.stats.matk * 110) / 100;
                pet.stats.def = (pet.stats.def * 108) / 100;
                pet.stats.mdef = (pet.stats.mdef * 108) / 100;
            }
            pet.max_hp = pet.stats.hp;
            pet.hp = pet.max_hp;
            return;
        }
    }

    team.has_boss_bloodline = false;
    team.wish_uses_left = 2;
}

impl BattleState {
    pub fn new(
        db: &SimDatabase,
        team1: &[TeamSlotSpec],
        team2: &[TeamSlotSpec],
    ) -> Result<Self, String> {
        Self::new_with_magic(db, team1, team2, "愿力强化", "愿力强化")
    }

    pub fn new_with_magic(
        db: &SimDatabase,
        team1: &[TeamSlotSpec],
        team2: &[TeamSlotSpec],
        p1_magic: &str,
        p2_magic: &str,
    ) -> Result<Self, String> {
        let mut t1 = build_team_state(db, team1)?;
        let mut t2 = build_team_state(db, team2)?;
        apply_team_magic(db, team1, &mut t1, p1_magic);
        apply_team_magic(db, team2, &mut t2, p2_magic);
        let m1 = t1.pets.len() as u8;
        let m2 = t2.pets.len() as u8;
        Ok(Self {
            turn: 0,
            phase: TurnPhase::Simultaneous,
            weather: Weather::Clear,
            teams: [t1, t2],
            magic_left: [m1, m2],
        })
    }

    pub fn effective_skill_cost(&self, side: Side, slot: usize, db: &SimDatabase) -> i32 {
        let team = &self.teams[side.idx()];
        let pet = team.active_pet();
        let Some(&sid) = pet.skills.get(slot) else {
            return 99;
        };
        let sk = &db.skills[sid];
        let mut cost = sk.cost + pet.skill_perm_cost_delta[slot];
        if self.weather == Weather::Sandstorm && sk.skill_type == "地" {
            cost /= 2;
        }
        let wet = team.marks.pos_stacks(PositiveMark::Wet) as i32;
        cost -= wet;
        if sk.macro_cat == MacroCategory::Attack {
            let charge = team.marks.pos_stacks(PositiveMark::Charge) as i32;
            cost += charge;
        }
        cost += pet.temp_cost_penalty;
        cost.max(0)
    }

    pub fn effective_speed(&self, side: Side) -> i32 {
        let team = &self.teams[side.idx()];
        let pet = team.active_pet();
        let slow = team.marks.neg_stacks(NegativeMark::Slow) as i32 * 10;
        let base = pet.stats.spd + pet.stages.spd_flat - slow;
        let mult = (1.0 + pet.stages.spd_pct).max(0.25);
        ((base as f64) * mult).round().max(1.0) as i32
    }

    pub fn legal_actions(&self, side: Side, db: &SimDatabase) -> [bool; NUM_ACTIONS] {
        let mut mask = [false; NUM_ACTIONS];
        match self.phase {
            TurnPhase::Finished { .. } => return mask,
            TurnPhase::ForcedSwitch { p1_needs, p2_needs } => {
                let needs = match side {
                    Side::P1 => p1_needs,
                    Side::P2 => p2_needs,
                };
                if !needs {
                    mask[12] = true; // NoOp
                    return mask;
                }
                let team = &self.teams[side.idx()];
                for (i, p) in team.pets.iter().enumerate() {
                    if i != team.active && p.alive && i < 6 {
                        mask[4 + i] = true;
                    }
                }
                if !mask[4..10].iter().any(|&v| v) {
                    mask[12] = true;
                }
                return mask;
            }
            TurnPhase::Simultaneous => {}
        }

        let team = &self.teams[side.idx()];
        let pet = team.active_pet();
        if !pet.alive {
            // Defensive fallback
            for (i, p) in team.pets.iter().enumerate() {
                if i != team.active && p.alive && i < 6 {
                    mask[4 + i] = true;
                }
            }
            return mask;
        }

        // Skills 0..4
        for (slot, &sid) in pet.skills.iter().enumerate().take(4) {
            let sk = &db.skills[sid];
            if sk.macro_cat == MacroCategory::Defense && pet.defense_on_cd {
                continue;
            }
            let cost = self.effective_skill_cost(side, slot, db);
            if pet.energy >= cost {
                mask[slot] = true;
            }
        }

        // Bench switches 4..10
        if pet.cannot_switch_turns == 0 {
            for (i, p) in team.pets.iter().enumerate() {
                if i != team.active && p.alive && i < 6 {
                    mask[4 + i] = true;
                }
            }
        }

        // GatherEnergy (10): always legal during Simultaneous
        mask[10] = true;

        // WishImpact (11): legal if !has_boss_bloodline, uses > 0, cd == 0, energy >= 2
        if !team.has_boss_bloodline && team.wish_uses_left > 0 && team.wish_cd == 0 && pet.energy >= 2
        {
            mask[11] = true;
        }

        mask
    }

    pub fn observe(&self, side: Side, db: &SimDatabase) -> Observation {
        let opp = side.opponent();
        let my_team = &self.teams[side.idx()];
        let opp_team = &self.teams[opp.idx()];
        let my_active = my_team.active_pet();
        let opp_active = opp_team.active_pet();

        let opp_species = &db.pets[opp_active.species_id];
        let opp_est_stats = compute_stats(&opp_species.base_stats, PVP_LEVEL, "平衡", &[]);

        let my_skills = (0..4)
            .map(|slot| {
                my_active.skills.get(slot).map(|&sid| {
                    let sk = &db.skills[sid];
                    let t_mult = type_multiplier(
                        &db.type_chart,
                        &sk.skill_type,
                        &opp_species.types,
                        ResistRule::Multiplicative,
                    );
                    let est_dmg_pct = if sk.macro_cat == MacroCategory::Attack {
                        let pwr = sk.power.unwrap_or(60) + my_active.skill_perm_power_bonus[slot];
                        let is_phys = sk.category == "物理";
                        let a_s = if is_phys {
                            my_active.stats.atk
                        } else {
                            my_active.stats.matk
                        } as f64;
                        let d_s = if is_phys {
                            opp_est_stats.def
                        } else {
                            opp_est_stats.mdef
                        } as f64;
                        let dmg = calculate_hit_damage(
                            a_s,
                            d_s,
                            pwr,
                            &my_active.types,
                            &sk.skill_type,
                            &opp_species.types,
                            &db.type_chart,
                            ResistRule::Multiplicative,
                            1.0,
                            self.weather,
                            1.0,
                            0.0,
                            sk.base_hits
                                + if sk.is_combo_skill {
                                    my_active.combo_bonus
                                } else {
                                    0
                                },
                            1.0,
                            PVP_LEVEL,
                        );
                        (dmg as f64 / opp_est_stats.hp.max(1) as f64) * 100.0
                    } else {
                        0.0
                    };
                    ObservedSkill {
                        skill_id: sid,
                        name: sk.name.clone(),
                        cost: self.effective_skill_cost(side, slot, db),
                        macro_cat: sk.macro_cat,
                        power: sk.power.unwrap_or(0) + my_active.skill_perm_power_bonus[slot],
                        type_mult: t_mult as f32,
                        est_dmg_pct: est_dmg_pct as f32,
                    }
                })
            })
            .collect();

        let opp_revealed_skills: Vec<usize> = opp_active
            .skills
            .iter()
            .enumerate()
            .filter_map(|(i, &sid)| {
                if opp_active.revealed_skills.get(i).copied().unwrap_or(false) {
                    Some(sid)
                } else {
                    None
                }
            })
            .collect();

        let my_bench = my_team
            .pets
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let off_m = p
                    .types
                    .iter()
                    .map(|t| {
                        type_multiplier(
                            &db.type_chart,
                            t,
                            &opp_species.types,
                            ResistRule::Multiplicative,
                        )
                    })
                    .fold(0.0_f64, f64::max);
                let def_m = opp_species
                    .types
                    .iter()
                    .map(|t| {
                        type_multiplier(
                            &db.type_chart,
                            t,
                            &p.types,
                            ResistRule::Multiplicative,
                        )
                    })
                    .fold(0.0_f64, f64::max);
                ObservedBenchPet {
                    slot: i,
                    species_id: p.species_id,
                    name: p.name.clone(),
                    alive: p.alive,
                    hp_pct: p.hp_pct(),
                    energy: p.energy,
                    is_active: i == my_team.active,
                    off_mult: off_m as f32,
                    def_mult: def_m as f32,
                }
            })
            .collect();

        let opp_revealed_bench = opp_team
            .pets
            .iter()
            .enumerate()
            .filter(|(_, p)| p.revealed_to_opp)
            .map(|(i, p)| ObservedBenchPet {
                slot: i,
                species_id: p.species_id,
                name: p.name.clone(),
                alive: p.alive,
                hp_pct: p.hp_pct(),
                energy: p.energy,
                is_active: i == opp_team.active,
                off_mult: 1.0,
                def_mult: 1.0,
            })
            .collect();

        let my_off_mult = my_active
            .types
            .iter()
            .map(|t| {
                type_multiplier(
                    &db.type_chart,
                    t,
                    &opp_species.types,
                    ResistRule::Multiplicative,
                )
            })
            .fold(0.0_f64, f64::max) as f32;
        let opp_off_mult = opp_species
            .types
            .iter()
            .map(|t| {
                type_multiplier(
                    &db.type_chart,
                    t,
                    &my_active.types,
                    ResistRule::Multiplicative,
                )
            })
            .fold(0.0_f64, f64::max) as f32;
        let my_spd = self.effective_speed(side);
        let speed_diff_norm = ((my_spd - opp_est_stats.spd) as f32 / 200.0).clamp(-1.5, 1.5);
        let combo_bonus_norm = (my_active.combo_bonus as f32 / 5.0).clamp(0.0, 2.0);

        Observation {
            perspective: side,
            turn: self.turn,
            phase: self.phase,
            weather: self.weather,
            my_magic: self.magic_left[side.idx()],
            opp_magic: self.magic_left[opp.idx()],
            my_active_species: my_active.species_id,
            my_active_hp_pct: my_active.hp_pct(),
            my_active_energy: my_active.energy,
            my_active_speed: self.effective_speed(side),
            my_defense_on_cd: my_active.defense_on_cd,
            my_cannot_switch: my_active.cannot_switch_turns > 0,
            my_wish_uses_left: my_team.wish_uses_left,
            my_wish_cd: my_team.wish_cd,
            my_skills,
            my_bench,
            my_marks: my_team.marks.clone(),
            my_debuffs: my_active.debuffs.clone(),
            my_stages: my_active.stages.clone(),
            opp_active_species: opp_active.species_id,
            opp_active_name: opp_active.name.clone(),
            opp_active_hp_pct: opp_active.hp_pct(),
            opp_active_energy: opp_active.energy,
            opp_active_alive: opp_active.alive,
            opp_defense_on_cd: opp_active.defense_on_cd,
            opp_revealed_skills,
            opp_revealed_bench,
            opp_alive_count: opp_team.alive_count(),
            opp_marks: opp_team.marks.clone(),
            opp_debuffs: opp_active.debuffs.clone(),
            opp_stages: opp_active.stages.clone(),
            legal_actions: self.legal_actions(side, db),
            my_off_mult,
            opp_off_mult,
            speed_diff_norm,
            combo_bonus_norm,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ObservedSkill {
    pub skill_id: usize,
    pub name: String,
    pub cost: i32,
    pub macro_cat: MacroCategory,
    pub power: i32,
    pub type_mult: f32,
    pub est_dmg_pct: f32,
}

#[derive(Debug, Clone)]
pub struct ObservedBenchPet {
    pub slot: usize,
    pub species_id: usize,
    pub name: String,
    pub alive: bool,
    pub hp_pct: f64,
    pub energy: i32,
    pub is_active: bool,
    pub off_mult: f32,
    pub def_mult: f32,
}

pub const OBS_DIM: usize = 98;

#[derive(Debug, Clone)]
pub struct Observation {
    pub perspective: Side,
    pub turn: u32,
    pub phase: TurnPhase,
    pub weather: Weather,
    pub my_magic: u8,
    pub opp_magic: u8,
    pub my_active_species: usize,
    pub my_active_hp_pct: f64,
    pub my_active_energy: i32,
    pub my_active_speed: i32,
    pub my_defense_on_cd: bool,
    pub my_cannot_switch: bool,
    pub my_wish_uses_left: u8,
    pub my_wish_cd: u8,
    pub my_skills: Vec<Option<ObservedSkill>>,
    pub my_bench: Vec<ObservedBenchPet>,
    pub my_marks: FieldMarks,
    pub my_debuffs: PetDebuffs,
    pub my_stages: StatStages,
    pub opp_active_species: usize,
    pub opp_active_name: String,
    pub opp_active_hp_pct: f64,
    pub opp_active_energy: i32,
    pub opp_active_alive: bool,
    pub opp_defense_on_cd: bool,
    pub opp_revealed_skills: Vec<usize>,
    pub opp_revealed_bench: Vec<ObservedBenchPet>,
    pub opp_alive_count: usize,
    pub opp_marks: FieldMarks,
    pub opp_debuffs: PetDebuffs,
    pub opp_stages: StatStages,
    pub legal_actions: [bool; NUM_ACTIONS],
    pub my_off_mult: f32,
    pub opp_off_mult: f32,
    pub speed_diff_norm: f32,
    pub combo_bonus_norm: f32,
}

impl Observation {
    /// Converts the imperfect-information state into a fixed-length (`OBS_DIM`) normalized float tensor.
    pub fn to_feature_vec(&self) -> Vec<f32> {
        let mut v = Vec::with_capacity(OBS_DIM);

        // 1. Global scalars (10)
        v.push((self.turn as f32 / 100.0).clamp(0.0, 1.0));
        v.push(match self.phase {
            TurnPhase::Simultaneous => 0.0,
            TurnPhase::ForcedSwitch { .. } => 0.5,
            TurnPhase::Finished { .. } => 1.0,
        });
        v.push(if self.weather == Weather::Clear { 1.0 } else { 0.0 });
        v.push(if self.weather == Weather::Rain { 1.0 } else { 0.0 });
        v.push(if self.weather == Weather::Blizzard { 1.0 } else { 0.0 });
        v.push(if self.weather == Weather::Sandstorm { 1.0 } else { 0.0 });
        v.push(self.my_magic as f32 / 6.0);
        v.push(self.opp_magic as f32 / 6.0);
        v.push(self.opp_alive_count as f32 / 6.0);
        v.push((self.my_active_speed as f32 / 350.0).clamp(0.0, 2.0));

        // 2. My active state (12)
        v.push((self.my_active_hp_pct as f32 / 100.0).clamp(0.0, 1.0));
        v.push((self.my_active_energy as f32 / 10.0).clamp(0.0, 1.0));
        v.push(if self.my_defense_on_cd { 1.0 } else { 0.0 });
        v.push(if self.my_cannot_switch { 1.0 } else { 0.0 });
        v.push(self.my_wish_uses_left as f32 / 2.0);
        v.push(self.my_wish_cd as f32 / 3.0);
        v.push((self.my_debuffs.freeze as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.my_debuffs.poison as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.my_debuffs.burn as f32 / 10.0).clamp(0.0, 2.0));
        v.push(if self.my_debuffs.leech { 1.0 } else { 0.0 });
        v.push(((self.my_stages.atk_up - self.my_stages.atk_down) as f32).clamp(-2.0, 2.0));
        v.push(((self.my_stages.matk_up - self.my_stages.matk_down) as f32).clamp(-2.0, 2.0));

        // 3. Opp active visible state (10)
        v.push((self.opp_active_hp_pct as f32 / 100.0).clamp(0.0, 1.0));
        v.push((self.opp_active_energy as f32 / 10.0).clamp(0.0, 1.0));
        v.push(if self.opp_active_alive { 1.0 } else { 0.0 });
        v.push(if self.opp_defense_on_cd { 1.0 } else { 0.0 });
        v.push((self.opp_debuffs.freeze as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.opp_debuffs.poison as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.opp_debuffs.burn as f32 / 10.0).clamp(0.0, 2.0));
        v.push(if self.opp_debuffs.leech { 1.0 } else { 0.0 });
        v.push(((self.opp_stages.atk_up - self.opp_stages.atk_down) as f32).clamp(-2.0, 2.0));
        v.push(((self.opp_stages.matk_up - self.opp_stages.matk_down) as f32).clamp(-2.0, 2.0));

        // 4. Field marks summary (4)
        v.push(
            (self.my_marks.positive.map(|(_, s)| s as f32).unwrap_or(0.0) / 5.0).clamp(0.0, 2.0),
        );
        v.push(
            (self.my_marks.negative.map(|(_, s)| s as f32).unwrap_or(0.0) / 5.0).clamp(0.0, 2.0),
        );
        v.push(
            (self.opp_marks.positive.map(|(_, s)| s as f32).unwrap_or(0.0) / 5.0).clamp(0.0, 2.0),
        );
        v.push(
            (self.opp_marks.negative.map(|(_, s)| s as f32).unwrap_or(0.0) / 5.0).clamp(0.0, 2.0),
        );

        // 5. My 4 skills (4 * 4 = 16)
        for slot in 0..4 {
            if let Some(Some(sk)) = self.my_skills.get(slot) {
                v.push((sk.cost as f32 / 10.0).clamp(0.0, 1.5));
                v.push((sk.power as f32 / 150.0).clamp(0.0, 2.0));
                v.push(match sk.macro_cat {
                    MacroCategory::Attack => 1.0,
                    MacroCategory::Defense => 0.5,
                    MacroCategory::Status => 0.0,
                });
                v.push(if self.legal_actions[slot] { 1.0 } else { 0.0 });
            } else {
                v.extend_from_slice(&[0.0, 0.0, 0.0, 0.0]);
            }
        }

        // 6. My 6 bench slots HP/alive (6 * 2 = 12) + 4 revealed opp skill count + legal action summary
        for i in 0..6 {
            if let Some(p) = self.my_bench.get(i) {
                v.push(if p.alive {
                    (p.hp_pct as f32 / 100.0).clamp(0.0, 1.0)
                } else {
                    0.0
                });
                v.push(if p.is_active { 1.0 } else { 0.0 });
            } else {
                v.push(0.0);
                v.push(0.0);
            }
        }

        // 7. Extra indicators (10) -> total 10 + 12 + 10 + 4 + 16 + 12 + 10 = 74
        v.push((self.opp_revealed_skills.len() as f32 / 4.0).clamp(0.0, 1.0));
        v.push((self.opp_revealed_bench.len() as f32 / 6.0).clamp(0.0, 1.0));
        v.push(if self.legal_actions[10] { 1.0 } else { 0.0 });
        v.push(if self.legal_actions[11] { 1.0 } else { 0.0 });
        v.push(if self.legal_actions[12] { 1.0 } else { 0.0 });
        v.push((self.my_marks.neg_stacks(NegativeMark::Starfall) as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.opp_marks.neg_stacks(NegativeMark::Starfall) as f32 / 10.0).clamp(0.0, 2.0));
        v.push((self.my_marks.neg_stacks(NegativeMark::Thorns) as f32 / 3.0).clamp(0.0, 2.0));
        v.push((self.opp_marks.neg_stacks(NegativeMark::Thorns) as f32 / 3.0).clamp(0.0, 2.0));
        v.push((self.my_active_species as f32 / 1000.0).clamp(0.0, 1.0));

        // 8. Tactical matchup features (+24) -> total 98
        for slot in 0..4 {
            if let Some(Some(sk)) = self.my_skills.get(slot) {
                v.push((sk.type_mult / 3.0).clamp(0.0, 1.5));
                v.push((sk.est_dmg_pct / 100.0).clamp(0.0, 2.0));
            } else {
                v.push(0.0);
                v.push(0.0);
            }
        }
        for i in 0..6 {
            if let Some(p) = self.my_bench.get(i) {
                v.push((p.off_mult / 3.0).clamp(0.0, 1.5));
                v.push((p.def_mult / 3.0).clamp(0.0, 1.5));
            } else {
                v.push(0.0);
                v.push(0.0);
            }
        }
        v.push((self.my_off_mult / 3.0).clamp(0.0, 1.5));
        v.push((self.opp_off_mult / 3.0).clamp(0.0, 1.5));
        v.push(self.speed_diff_norm);
        v.push(self.combo_bonus_norm);

        debug_assert_eq!(v.len(), OBS_DIM);
        v
    }
}

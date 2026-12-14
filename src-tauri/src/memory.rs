use crate::damage::infer_hp_iv_from_max_hp;
use crate::knowledge::KnowledgeBase;
use crate::models::{
    AutoTeamSlot, BannerEvent, BattleScene, BattleState, TeamPetBuild, UserTeamConfig,
};
use crate::replay::{MatchReplay, ReplayTurn};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct MatchMemory {
    pub last_scene: BattleScene,
    pub enemy_skills_by_pet: HashMap<String, Vec<String>>,
    pub enemy_revealed_pets: Vec<String>,
    pub auto_detected_team: Vec<String>,
    pub auto_team_slots: Vec<AutoTeamSlot>,
    pub self_skills_by_pet: HashMap<String, Vec<String>>,
    pub live_team_overrides: HashMap<String, TeamPetBuild>,
    pub recent_events: Vec<BannerEvent>,
    pub enemy_defense_on_cd: bool,
    pub self_exact_speed_by_pet: HashMap<String, i32>,
    pub enemy_exact_speed_range_by_pet: HashMap<String, (i32, i32)>,
    pub self_fainted_pets: Vec<String>,
    pub enemy_fainted_pets: Vec<String>,
    pub last_self_pet: String,
    pub last_enemy_pet: String,
    pub last_self_fainted_count: Option<u8>,
    pub last_enemy_fainted_count: Option<u8>,
    pub current_replay: MatchReplay,
}

fn mark_fainted(list: &mut Vec<String>, name: &str) {
    let trimmed = name.trim();
    if !trimmed.is_empty() && !list.iter().any(|p| p == trimmed) {
        list.push(trimmed.to_string());
    }
}

fn unmark_fainted(list: &mut Vec<String>, name: &str) {
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        list.retain(|p| p != trimmed);
    }
}

impl MatchMemory {
    pub fn reset(&mut self) {
        self.enemy_skills_by_pet.clear();
        self.enemy_revealed_pets.clear();
        self.auto_detected_team.clear();
        self.auto_team_slots.clear();
        self.self_skills_by_pet.clear();
        self.live_team_overrides.clear();
        self.recent_events.clear();
        self.enemy_defense_on_cd = false;
        self.self_exact_speed_by_pet.clear();
        self.enemy_exact_speed_range_by_pet.clear();
        self.self_fainted_pets.clear();
        self.enemy_fainted_pets.clear();
        self.last_self_pet.clear();
        self.last_enemy_pet.clear();
        self.last_self_fainted_count = None;
        self.last_enemy_fainted_count = None;
        self.current_replay = MatchReplay::new();
    }

    pub fn toggle_fainted(&mut self, side: &str, pet_name: &str, kb: &KnowledgeBase) {
        let canon = kb
            .match_pet(pet_name)
            .unwrap_or_else(|| pet_name.trim().to_string());
        if canon.is_empty() {
            return;
        }
        let target = if side == "enemy" {
            &mut self.enemy_fainted_pets
        } else {
            &mut self.self_fainted_pets
        };
        if target.iter().any(|p| p == &canon) {
            target.retain(|p| p != &canon);
        } else {
            target.push(canon);
        }
    }

    pub fn set_live_override(&mut self, build: TeamPetBuild) {
        if !build.pet_name.trim().is_empty() {
            self.live_team_overrides
                .insert(build.pet_name.clone(), build);
        }
    }

    fn upsert_auto_slot(&mut self, incoming: AutoTeamSlot) {
        if incoming.pet_name.is_empty() {
            return;
        }
        if !self.auto_detected_team.contains(&incoming.pet_name) {
            self.auto_detected_team.push(incoming.pet_name.clone());
        }
        if let Some(existing) = self
            .auto_team_slots
            .iter_mut()
            .find(|s| s.pet_name == incoming.pet_name)
        {
            if incoming.hp_max.is_some() {
                existing.hp_max = incoming.hp_max;
            }
            if incoming.inferred_hp_iv.is_some() {
                existing.inferred_hp_iv = incoming.inferred_hp_iv;
            }
        } else {
            self.auto_team_slots.push(incoming);
        }
    }

    pub fn update_from_state(&mut self, state: &BattleState, kb: &KnowledgeBase) {
        // Reset memory automatically when entering a new match lead selection from Overworld
        if self.last_scene == BattleScene::Overworld && state.scene == BattleScene::LeadSelection {
            self.reset();
        }
        self.last_scene = state.scene;

        for slot in &state.auto_team_slots {
            self.upsert_auto_slot(slot.clone());
        }
        for p in &state.auto_team_pets {
            if !p.is_empty()
                && !self
                    .auto_team_slots
                    .iter()
                    .any(|s| s.pet_name == *p)
            {
                self.upsert_auto_slot(AutoTeamSlot {
                    pet_name: p.clone(),
                    hp_max: None,
                    inferred_hp_iv: None,
                });
            }
        }

        // Remember observed self skills & live max HP whenever active on field
        if matches!(
            state.scene,
            BattleScene::BattleTurnReady | BattleScene::SwitchMenu | BattleScene::BattleAnimation
        ) && !state.self_unit.name.is_empty()
            && kb.match_pet(&state.self_unit.name).is_some()
        {
            let self_name = state.self_unit.name.clone();
            if let Some(hp) = state.self_unit.hp_max.filter(|&h| h > 0) {
                let inf = kb
                    .get_pet(&self_name)
                    .map(|p| infer_hp_iv_from_max_hp(p, hp, state.self_unit.level.max(1)));
                self.upsert_auto_slot(AutoTeamSlot {
                    pet_name: self_name.clone(),
                    hp_max: Some(hp),
                    inferred_hp_iv: inf,
                });
            }

            if state.scene == BattleScene::BattleTurnReady {
                let list = self.self_skills_by_pet.entry(self_name).or_default();
                for sk in &state.self_skills {
                    let nm = if !sk.name.is_empty() {
                        &sk.name
                    } else {
                        &sk.raw_name
                    };
                    if !nm.is_empty() && kb.match_skill(nm).is_some() && !list.contains(nm) {
                        list.push(nm.clone());
                    }
                }
            }
        }

        if !state.enemy_unit.name.is_empty()
            && !self.enemy_revealed_pets.contains(&state.enemy_unit.name)
            && state.scene != BattleScene::Overworld
            && state.scene != BattleScene::LeadSelection
        {
            self.enemy_revealed_pets.push(state.enemy_unit.name.clone());
        }

        // In-battle speed popup caching + self/enemy faint tracking
        if !matches!(state.scene, BattleScene::Overworld | BattleScene::LeadSelection) {
            let cur_self = state.self_unit.name.trim().to_string();
            let cur_enemy = state.enemy_unit.name.trim().to_string();

            if let Some(sc) = &state.speed_compare {
                if let Some(spd) = sc.self_speed {
                    let self_key = if !cur_self.is_empty() {
                        cur_self.clone()
                    } else {
                        self.last_self_pet.clone()
                    };
                    if !self_key.is_empty() {
                        self.self_exact_speed_by_pet.insert(self_key, spd);
                    }
                }
                if let Some(range) = sc.enemy_speed_range {
                    let enemy_key = if !cur_enemy.is_empty() {
                        cur_enemy.clone()
                    } else {
                        self.last_enemy_pet.clone()
                    };
                    if !enemy_key.is_empty() {
                        self.enemy_exact_speed_range_by_pet.insert(enemy_key, range);
                    }
                }
            }

            // Self faint tracking: direct 0 HP, transition bump on red dots, and revive auto-heal
            if !cur_self.is_empty() && state.self_unit.hp_current == Some(0) {
                mark_fainted(&mut self.self_fainted_pets, &cur_self);
            } else if let Some(prev) = self.last_self_fainted_count {
                if state.self_fainted_count > prev {
                    if !self.last_self_pet.is_empty()
                        && !cur_self.is_empty()
                        && self.last_self_pet != cur_self
                    {
                        mark_fainted(&mut self.self_fainted_pets, &self.last_self_pet);
                    } else if !cur_self.is_empty()
                        && state.self_unit.hp_current.map_or(true, |hp| hp == 0)
                    {
                        mark_fainted(&mut self.self_fainted_pets, &cur_self);
                    }
                }
            }
            if !cur_self.is_empty() && state.self_unit.hp_current.is_some_and(|hp| hp > 0) {
                unmark_fainted(&mut self.self_fainted_pets, &cur_self);
            }
            if !cur_self.is_empty() {
                self.last_self_pet = cur_self.clone();
            }
            if state.self_unit.hp_max.is_some() || !cur_self.is_empty() {
                self.last_self_fainted_count = Some(state.self_fainted_count);
            }

            // Enemy faint tracking: direct 0%, transition bump on red dots, and revive auto-heal
            if !cur_enemy.is_empty() && state.enemy_unit.hp_percent == Some(0.0) {
                mark_fainted(&mut self.enemy_fainted_pets, &cur_enemy);
            } else if let Some(prev) = self.last_enemy_fainted_count {
                if state.enemy_fainted_count > prev {
                    if !self.last_enemy_pet.is_empty()
                        && !cur_enemy.is_empty()
                        && self.last_enemy_pet != cur_enemy
                    {
                        mark_fainted(&mut self.enemy_fainted_pets, &self.last_enemy_pet);
                    } else if !cur_enemy.is_empty()
                        && state.enemy_unit.hp_percent.map_or(true, |p| p <= 0.0)
                    {
                        mark_fainted(&mut self.enemy_fainted_pets, &cur_enemy);
                    }
                }
            }
            if !cur_enemy.is_empty() && state.enemy_unit.hp_percent.is_some_and(|p| p > 0.0) {
                unmark_fainted(&mut self.enemy_fainted_pets, &cur_enemy);
            }
            if !cur_enemy.is_empty() {
                self.last_enemy_pet = cur_enemy.clone();
            }
            if state.enemy_unit.hp_percent.is_some() || !cur_enemy.is_empty() {
                self.last_enemy_fainted_count = Some(state.enemy_fainted_count);
            }
        }

        let mut new_events_this_step = Vec::new();

        for ev in &state.banner_events {
            if ev.side == "enemy" {
                if ev.kind == "summon" {
                    self.enemy_defense_on_cd = false;
                } else if ev.kind == "cast" {
                    if let Some(sk_name) = &ev.skill_name {
                        let is_def = kb
                            .get_skill(sk_name)
                            .map(|sk| {
                                sk.category == "防御" || sk.tags.iter().any(|t| t == "defense")
                            })
                            .unwrap_or(false);
                        self.enemy_defense_on_cd = is_def;
                    }
                }

                if !ev.pet_name.is_empty() && !self.enemy_revealed_pets.contains(&ev.pet_name) {
                    self.enemy_revealed_pets.push(ev.pet_name.clone());
                }
                if let Some(sk) = &ev.skill_name {
                    let target_pet = if !ev.pet_name.is_empty() {
                        ev.pet_name.clone()
                    } else {
                        state.enemy_unit.name.clone()
                    };
                    if !target_pet.is_empty() {
                        let list = self.enemy_skills_by_pet.entry(target_pet).or_default();
                        if !list.contains(sk) {
                            list.push(sk.clone());
                        }
                    }
                }
            }
            let duplicate = self.recent_events.iter().any(|prev| {
                prev.side == ev.side
                    && prev.kind == ev.kind
                    && prev.pet_name == ev.pet_name
                    && prev.skill_name == ev.skill_name
            });
            if !duplicate {
                self.recent_events.insert(0, ev.clone());
                if self.recent_events.len() > 12 {
                    self.recent_events.truncate(12);
                }
                new_events_this_step.push(ev.clone());
            }
        }

        // Update structured replay log
        self.current_replay.self_team = self.auto_detected_team.clone();
        self.current_replay.enemy_revealed_pets = self.enemy_revealed_pets.clone();
        self.current_replay.enemy_skills_by_pet = self.enemy_skills_by_pet.clone();

        if state.scene == BattleScene::BattleTurnReady && !state.self_unit.name.is_empty() {
            let skill_names: Vec<String> = state
                .self_skills
                .iter()
                .map(|s| {
                    if !s.name.is_empty() {
                        s.name.clone()
                    } else {
                        s.raw_name.clone()
                    }
                })
                .filter(|n| !n.is_empty())
                .collect();

            let changed_from_last = self.current_replay.turns.last().map_or(true, |last| {
                last.self_pet != state.self_unit.name
                    || last.enemy_pet != state.enemy_unit.name
                    || last.self_hp_cur != state.self_unit.hp_current
                    || last.self_energy != state.self_unit.energy
                    || last.enemy_hp_pct != state.enemy_unit.hp_percent
                    || last.enemy_energy != state.enemy_unit.energy
                    || last.enemy_defense_on_cd != self.enemy_defense_on_cd
            });

            if changed_from_last {
                let turn_index = self.current_replay.turns.len() + 1;
                self.current_replay.turns.push(ReplayTurn {
                    turn_index,
                    timestamp: state.timestamp.clone(),
                    self_pet: state.self_unit.name.clone(),
                    self_hp_cur: state.self_unit.hp_current,
                    self_hp_max: state.self_unit.hp_max,
                    self_energy: state.self_unit.energy,
                    enemy_pet: state.enemy_unit.name.clone(),
                    enemy_hp_pct: state.enemy_unit.hp_percent,
                    enemy_energy: state.enemy_unit.energy,
                    enemy_defense_on_cd: self.enemy_defense_on_cd,
                    self_skills: skill_names,
                    recommended_action: String::new(),
                    observed_events: new_events_this_step,
                });
            } else if !new_events_this_step.is_empty() {
                if let Some(last) = self.current_replay.turns.last_mut() {
                    last.observed_events.extend(new_events_this_step);
                }
            }
        } else if !new_events_this_step.is_empty() {
            if let Some(last) = self.current_replay.turns.last_mut() {
                last.observed_events.extend(new_events_this_step);
            }
        }
    }

    pub fn record_recommendation(&mut self, summary: &str) {
        if let Some(last) = self.current_replay.turns.last_mut() {
            if last.recommended_action.is_empty() {
                last.recommended_action = summary.to_string();
            }
        }
    }

    pub fn observed_skills_for_enemy(&self, enemy_name: &str, manual: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(list) = self.enemy_skills_by_pet.get(enemy_name) {
            for s in list {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
        }
        for s in manual {
            if !s.is_empty() && !out.contains(s) {
                out.push(s.clone());
            }
        }
        out
    }

    fn enrich_slot(
        &self,
        mut build: TeamPetBuild,
        auto_slot: Option<&AutoTeamSlot>,
    ) -> TeamPetBuild {
        if let Some(ov) = self.live_team_overrides.get(&build.pet_name) {
            build.nature = ov.nature.clone();
            build.ivs = ov.ivs.clone();
            if !ov.bloodline.is_empty() {
                build.bloodline = ov.bloodline.clone();
            }
        }
        if let Some(slot) = auto_slot {
            if slot.hp_max.is_some() {
                build.hp_max_override = slot.hp_max;
            }
        }
        if let Some(obs_skills) = self.self_skills_by_pet.get(&build.pet_name) {
            for sk in obs_skills {
                if !build.skills.contains(sk) {
                    build.skills.push(sk.clone());
                }
            }
        }
        if let Some(&spd) = self.self_exact_speed_by_pet.get(&build.pet_name) {
            build.exact_speed = Some(spd);
        }
        build
    }

    /// Dual-mode team resolution:
    /// - If LeadSelection captured >=2 pets and NOT all exist in `saved_team`, enters non-destructive
    ///   random-team mode (`is_random_mode = true`) without mutating `saved_team`.
    /// - Returns `(effective_team, is_random_mode)`.
    pub fn effective_team(
        &self,
        saved_team: &UserTeamConfig,
        kb: &KnowledgeBase,
    ) -> (UserTeamConfig, bool) {
        if self.auto_detected_team.len() < 2 {
            let slots = saved_team
                .slots
                .iter()
                .map(|b| {
                    let canon = kb
                        .match_pet(&b.pet_name)
                        .unwrap_or_else(|| b.pet_name.clone());
                    let auto_slot = self.auto_team_slots.iter().find(|a| a.pet_name == canon);
                    self.enrich_slot(b.clone(), auto_slot)
                })
                .collect();
            return (
                UserTeamConfig {
                    team_name: saved_team.team_name.clone(),
                    slots,
                },
                false,
            );
        }

        let all_in_preset = self.auto_detected_team.iter().all(|name| {
            saved_team
                .slots
                .iter()
                .any(|s| kb.match_pet(&s.pet_name).as_deref() == Some(name.as_str()))
        });

        let slots = self
            .auto_detected_team
            .iter()
            .map(|name| {
                let auto_slot = self.auto_team_slots.iter().find(|a| a.pet_name == *name);
                if let Some(existing) = saved_team
                    .slots
                    .iter()
                    .find(|s| kb.match_pet(&s.pet_name).as_deref() == Some(name.as_str()))
                {
                    return self.enrich_slot(existing.clone(), auto_slot);
                }

                // Auto-infer up to 3 IVs: HP if observed >= midpoint, plus dominant offense + spd
                let mut ivs = Vec::new();
                if auto_slot.and_then(|s| s.inferred_hp_iv).unwrap_or(true) {
                    ivs.push("hp".to_string());
                }
                let primary_atk = kb
                    .get_pet(name)
                    .map(|p| {
                        let a = p.base_stats.get("atk").copied().unwrap_or(80);
                        let m = p.base_stats.get("matk").copied().unwrap_or(80);
                        if a > m {
                            "atk"
                        } else {
                            "matk"
                        }
                    })
                    .unwrap_or("matk");
                ivs.push(primary_atk.to_string());
                ivs.push("spd".to_string());
                ivs.truncate(3);

                let build = TeamPetBuild {
                    pet_name: name.clone(),
                    nature: "未知/随机".to_string(),
                    ivs,
                    skills: Vec::new(),
                    bloodline: String::new(),
                    is_boss_form: false,
                    hp_max_override: auto_slot.and_then(|s| s.hp_max),
                    exact_speed: None,
                };
                self.enrich_slot(build, auto_slot)
            })
            .collect();

        let team_name = if all_in_preset {
            saved_team.team_name.clone()
        } else {
            "本局自动识队 (随机/实机)".to_string()
        };

        (UserTeamConfig { team_name, slots }, !all_in_preset)
    }
}

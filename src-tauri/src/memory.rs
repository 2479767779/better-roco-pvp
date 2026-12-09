use crate::knowledge::KnowledgeBase;
use crate::models::{BannerEvent, BattleScene, BattleState, TeamPetBuild, UserTeamConfig};
use crate::replay::{MatchReplay, ReplayTurn};
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct MatchMemory {
    pub last_scene: BattleScene,
    pub enemy_skills_by_pet: HashMap<String, Vec<String>>,
    pub enemy_revealed_pets: Vec<String>,
    pub auto_detected_team: Vec<String>,
    pub recent_events: Vec<BannerEvent>,
    pub enemy_defense_on_cd: bool,
    pub current_replay: MatchReplay,
}

impl MatchMemory {
    pub fn reset(&mut self) {
        self.enemy_skills_by_pet.clear();
        self.enemy_revealed_pets.clear();
        self.auto_detected_team.clear();
        self.recent_events.clear();
        self.enemy_defense_on_cd = false;
        self.current_replay = MatchReplay::new();
    }

    pub fn update_from_state(&mut self, state: &BattleState, kb: &KnowledgeBase) {
        // Reset memory automatically when entering a new match lead selection from Overworld
        if self.last_scene == BattleScene::Overworld && state.scene == BattleScene::LeadSelection {
            self.reset();
        }
        self.last_scene = state.scene;

        if !state.auto_team_pets.is_empty() {
            for p in &state.auto_team_pets {
                if !self.auto_detected_team.contains(p) {
                    self.auto_detected_team.push(p.clone());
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

    /// If LeadSelection auto-scanned a Random Draft 6-pet roster, synthesize a dynamic team
    /// reusing any matching saved builds from `saved_team`.
    pub fn effective_team(&self, saved_team: &UserTeamConfig, kb: &KnowledgeBase) -> UserTeamConfig {
        if self.auto_detected_team.len() < 2 {
            return saved_team.clone();
        }
        let slots = self
            .auto_detected_team
            .iter()
            .map(|name| {
                if let Some(existing) = saved_team.slots.iter().find(|s| {
                    kb.match_pet(&s.pet_name).as_deref() == Some(name.as_str())
                }) {
                    existing.clone()
                } else {
                    TeamPetBuild {
                        pet_name: name.clone(),
                        nature: "平衡".to_string(),
                        ivs: vec!["hp".into(), "spd".into(), "matk".into()],
                        skills: vec![],
                        bloodline: String::new(),
                        is_boss_form: false,
                    }
                }
            })
            .collect();
        UserTeamConfig {
            team_name: "自动识别本局阵容".to_string(),
            slots,
        }
    }
}

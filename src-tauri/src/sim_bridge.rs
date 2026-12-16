use crate::damage::is_random_nature;
use crate::models::{
    BattleScene, BattleState, InferredSet, SimActionRec, SimAdvice, UserTeamConfig,
};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use roco_sim::data::{SimDatabase, TeamSlotSpec};
use roco_sim::effects::MacroCategory;
use roco_sim::engine::SimConfig;
use roco_sim::mcts::{HeuristicLeafEvaluator, ISMctsAgent};
use roco_sim::nn::PolicyValueNet;
use roco_sim::state::{Action, BattleState as SimBattleState, Side, TurnPhase};
use std::path::Path;
use std::sync::Arc;

pub struct SimRuntime {
    pub db: SimDatabase,
    pub net: Option<Arc<PolicyValueNet>>,
}

impl SimRuntime {
    pub fn load(data_dir: &Path) -> Option<Self> {
        let db = SimDatabase::load_from_dir(data_dir).ok()?;
        let model_path = data_dir.join("models").join("pvp_policy_value.json");
        let net = PolicyValueNet::from_file(&model_path).ok().map(Arc::new);
        Some(Self { db, net })
    }

    fn build_slot_spec(
        &self,
        pet_name: &str,
        nature: &str,
        ivs: &[String],
        preferred_skills: &[String],
        bloodline: &str,
    ) -> Option<TeamSlotSpec> {
        let &pid = self.db.pet_by_name.get(pet_name)?;
        let sp = &self.db.pets[pid];

        let mut chosen_skills = Vec::new();
        for s in preferred_skills {
            if !s.is_empty()
                && self.db.skill_by_name.contains_key(s)
                && !chosen_skills.contains(s)
            {
                chosen_skills.push(s.clone());
            }
            if chosen_skills.len() >= 4 {
                break;
            }
        }

        // Fill remaining slots from learnset (prefer STAB attacks then Defense/Status)
        if chosen_skills.len() < 4 {
            let mut candidates: Vec<(usize, i32)> = sp
                .learnset
                .iter()
                .copied()
                .map(|sid| {
                    let sk = &self.db.skills[sid];
                    let mut sc = sk.power.unwrap_or(0);
                    if sp.types.iter().any(|t| t == &sk.skill_type) {
                        sc += 45;
                    }
                    if sk.macro_cat != MacroCategory::Attack {
                        sc += 55;
                    }
                    if sk.cost <= 2 {
                        sc += 15;
                    }
                    (sid, sc)
                })
                .collect();
            candidates.sort_by(|a, b| b.1.cmp(&a.1));
            for (sid, _) in candidates {
                let sname = &self.db.skills[sid].name;
                if !chosen_skills.contains(sname) {
                    chosen_skills.push(sname.clone());
                }
                if chosen_skills.len() >= 4 {
                    break;
                }
            }
        }

        // Last resort if pet learnset was sparse in DB
        if chosen_skills.is_empty() {
            if let Some(first_sk) = self.db.skills.first() {
                chosen_skills.push(first_sk.name.clone());
            }
        }

        let clean_nature = nature
            .split('（')
            .next()
            .unwrap_or(nature)
            .split('(')
            .next()
            .unwrap_or(nature)
            .trim();
        let sim_nature = if is_random_nature(nature) || clean_nature.is_empty() {
            "平衡".to_string()
        } else {
            clean_nature.to_string()
        };

        let sim_ivs = if ivs.is_empty() {
            vec!["hp".to_string(), "matk".to_string(), "spd".to_string()]
        } else {
            ivs.to_vec()
        };

        let bl = if bloodline.trim().is_empty() {
            sp.types.first().cloned().unwrap_or_else(|| "普通".into())
        } else {
            bloodline.to_string()
        };

        Some(TeamSlotSpec {
            pet_name: pet_name.to_string(),
            nature: sim_nature,
            ivs: sim_ivs,
            skills: chosen_skills,
            bloodline: bl,
        })
    }

    pub fn evaluate_live_battle(
        &self,
        state: &BattleState,
        effective_team: &UserTeamConfig,
        inferred_sets: &[InferredSet],
    ) -> Option<SimAdvice> {
        if !matches!(
            state.scene,
            BattleScene::BattleTurnReady | BattleScene::SwitchMenu | BattleScene::ForcedSwitch
        ) {
            return None;
        }
        let self_name = if !state.self_unit.name.is_empty() {
            &state.self_unit.name
        } else {
            &state.self_unit.raw_name
        };
        let enemy_name = if !state.enemy_unit.name.is_empty() {
            &state.enemy_unit.name
        } else {
            &state.enemy_unit.raw_name
        };

        if !self.db.pet_by_name.contains_key(self_name)
            || !self.db.pet_by_name.contains_key(enemy_name)
        {
            return None;
        }

        // Build P1 team with active self pet at index 0
        let active_ocr_skills: Vec<String> = state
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

        let active_build = effective_team
            .slots
            .iter()
            .find(|s| s.pet_name == *self_name);

        let mut active_skills = active_ocr_skills;
        if let Some(b) = active_build {
            for sk in &b.skills {
                if !active_skills.contains(sk) {
                    active_skills.push(sk.clone());
                }
            }
        }

        let mut p1_specs = Vec::new();
        let active_spec = self.build_slot_spec(
            self_name,
            active_build.map(|b| b.nature.as_str()).unwrap_or("平衡"),
            active_build.map(|b| b.ivs.as_slice()).unwrap_or(&[]),
            &active_skills,
            active_build.map(|b| b.bloodline.as_str()).unwrap_or(""),
        )?;
        p1_specs.push(active_spec);

        for slot in &effective_team.slots {
            if p1_specs.len() >= 6 {
                break;
            }
            if slot.pet_name == *self_name {
                continue;
            }
            if let Some(spec) = self.build_slot_spec(
                &slot.pet_name,
                &slot.nature,
                &slot.ivs,
                &slot.skills,
                &slot.bloodline,
            ) {
                p1_specs.push(spec);
            }
        }

        // Build P2 team with active enemy pet at index 0
        let mut enemy_skills = state.enemy_observed_skills.clone();
        if let Some(top_set) = inferred_sets.first() {
            for sk in &top_set.skills {
                if !enemy_skills.contains(sk) {
                    enemy_skills.push(sk.clone());
                }
            }
        }
        let mut p2_specs = Vec::new();
        let enemy_spec = self.build_slot_spec(enemy_name, "平衡", &[], &enemy_skills, "")?;
        p2_specs.push(enemy_spec);

        for rev in &state.enemy_revealed_pets {
            if p2_specs.len() >= 6 {
                break;
            }
            if rev == enemy_name {
                continue;
            }
            if let Some(spec) = self.build_slot_spec(rev, "平衡", &[], &[], "") {
                p2_specs.push(spec);
            }
        }

        let p1_uses_evo = effective_team
            .slots
            .iter()
            .any(|s| s.is_boss_form && SimDatabase::can_use_evolution_power(&s.pet_name));
        let p1_magic = if p1_uses_evo { "进化之力" } else { "愿力强化" };

        let mut sim_state = SimBattleState::new_with_magic(
            &self.db,
            &p1_specs,
            &p2_specs,
            p1_magic,
            "愿力强化",
        )
        .ok()?;

        // Sync live HP / Energy / Defense CD / Fainted / Exact Speed
        {
            for pet in &mut sim_state.teams[0].pets {
                if state.self_fainted_pets.iter().any(|f| f == &pet.name) {
                    pet.alive = false;
                    pet.hp = 0;
                }
                if let Some(spd) = effective_team
                    .slots
                    .iter()
                    .find(|s| s.pet_name == pet.name)
                    .and_then(|s| s.exact_speed)
                {
                    pet.stats.spd = spd;
                }
            }
            let p1 = sim_state.teams[0].active_pet_mut();
            if let Some(spd) = state.self_exact_speed {
                p1.stats.spd = spd;
            }
            if let Some(hp_m) = state
                .self_unit
                .hp_max
                .or_else(|| active_build.and_then(|b| b.hp_max_override))
            {
                if hp_m > 0 {
                    p1.max_hp = hp_m;
                    p1.stats.hp = hp_m;
                }
            }
            if state.scene == BattleScene::ForcedSwitch || state.self_unit.hp_current == Some(0) {
                p1.hp = 0;
                p1.alive = false;
            } else if let Some(hp_c) = state.self_unit.hp_current {
                p1.hp = hp_c.clamp(1, p1.max_hp.max(1));
            } else {
                p1.hp = p1.max_hp;
            }
            p1.energy = state.self_unit.energy.unwrap_or(10).clamp(0, 10);
            p1.revealed_to_opp = true;
        }
        {
            for pet in &mut sim_state.teams[1].pets {
                if state.enemy_fainted_pets.iter().any(|f| f == &pet.name) {
                    pet.alive = false;
                    pet.hp = 0;
                }
            }
            let p2 = sim_state.teams[1].active_pet_mut();
            if let Some((lo, hi)) = state.enemy_exact_speed_range {
                p2.stats.spd = (lo + hi) / 2;
            }
            let pct = state.enemy_unit.hp_percent.unwrap_or(100.0);
            p2.hp = ((p2.max_hp as f64 * pct / 100.0).round() as i32).clamp(1, p2.max_hp.max(1));
            p2.energy = state.enemy_unit.energy.unwrap_or(10).clamp(0, 10);
            p2.defense_on_cd = state.enemy_defense_on_cd;
            p2.revealed_to_opp = true;
        }

        if state.scene == BattleScene::ForcedSwitch {
            if sim_state.teams[0].alive_count() == 0 {
                return None;
            }
            sim_state.phase = TurnPhase::ForcedSwitch {
                p1_needs: true,
                p2_needs: false,
            };
        }

        let cfg = SimConfig::default();
        let agent = ISMctsAgent::new(3, 24, 3, 1.4, 0.0);
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let (analysis, mut engine_label) = if let Some(net) = &self.net {
            (
                agent.analyze_with_evaluator(&sim_state, Side::P1, &self.db, &cfg, net.as_ref(), &mut rng),
                "IS-MCTS + PPO神经网络".to_string(),
            )
        } else {
            let heur = HeuristicLeafEvaluator;
            (
                agent.analyze_with_evaluator(&sim_state, Side::P1, &self.db, &cfg, &heur, &mut rng),
                "IS-MCTS 启发式推演".to_string(),
            )
        };
        if p1_uses_evo {
            engine_label.push_str(" · 进化之力");
        }

        let active_p1 = sim_state.teams[0].active_pet();
        let top_actions = analysis
            .actions
            .into_iter()
            .take(3)
            .map(|(act, prob, wr)| {
                let (label, action_kind) = match act {
                    Action::UseSkill(s) => {
                        let name = active_p1
                            .skills
                            .get(s as usize)
                            .map(|&sid| self.db.skills[sid].name.clone())
                            .unwrap_or_else(|| format!("技能{}", s + 1));
                        (format!("[{}] {}", s + 1, name), "skill".to_string())
                    }
                    Action::Switch(s) => {
                        let name = sim_state.teams[0]
                            .pets
                            .get(s as usize)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| format!("替补{}", s + 1));
                        (format!("切 [{name}]"), "switch".to_string())
                    }
                    Action::GatherEnergy => ("聚能 (+5★)".to_string(), "gather".to_string()),
                    Action::WishImpact => ("愿力冲击".to_string(), "wish".to_string()),
                    Action::NoOp => ("待机".to_string(), "noop".to_string()),
                };
                SimActionRec {
                    label,
                    action_kind,
                    visit_pct: ((prob * 1000.0).round() / 10.0),
                    winrate_pct: ((wr * 1000.0).round() / 10.0),
                }
            })
            .collect();

        Some(SimAdvice {
            engine_label,
            winrate_pct: (analysis.winrate * 1000.0).round() / 10.0,
            top_actions,
        })
    }
}

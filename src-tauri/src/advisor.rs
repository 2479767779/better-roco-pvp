use crate::damage::{
    calculate_damage, estimate_speed_range, estimate_stats, is_random_nature, ivs_from_list,
    nature_multipliers, reverse_kill_display_power,
};
use crate::knowledge::KnowledgeBase;
use crate::models::{
    BattleAdvice, BattleScene, BattleState, DamageEstimate, EnemyCounterSkill, EnemyThreat,
    HudBadge, InferredSet, KillLineInfo, PetData, RoiConfig, SimAdvice, SkillData, SkillEvaluation,
    SkillSlotState, SwitchCandidate, UserTeamConfig, WishImpactPreview,
};
use crate::sim_bridge::SimRuntime;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

fn dr_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"减伤\s*(\d+)%").unwrap())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MacroCategory {
    Attack,
    Defense,
    Status,
    SwitchOrGather,
}

#[derive(Debug, Clone)]
struct SkillMechanics {
    macro_cat: MacroCategory,
    priority: i32,
    counter_target: Option<MacroCategory>,
    counter_reflect: bool,
    counter_interrupt: bool,
    counter_power_mult: f64,
    damage_reduction: f64,
    is_switch_out: bool,
    is_dispel_mark: bool,
    is_dispel_buff: bool,
    is_heal: bool,
}

impl SkillMechanics {
    fn from_skill(sk: &SkillData) -> Self {
        let sum = sk.effect_summary.as_str();
        let macro_cat = if sk.category == "防御" || sk.tags.iter().any(|t| t == "defense") {
            MacroCategory::Defense
        } else if matches!(sk.category.as_str(), "物理" | "魔法") {
            MacroCategory::Attack
        } else {
            MacroCategory::Status
        };

        let mut priority = sk.priority;
        if priority == 0 {
            if sum.contains("先手+2") {
                priority = 2;
            } else if sum.contains("先手+1") {
                priority = 1;
            } else if sum.contains("先手-2") {
                priority = -2;
            } else if sum.contains("先手-1") {
                priority = -1;
            }
        }

        let counter_target = if sum.contains("应对攻击") {
            Some(MacroCategory::Attack)
        } else if sum.contains("应对防御") {
            Some(MacroCategory::Defense)
        } else if sum.contains("应对状态") {
            Some(MacroCategory::Status)
        } else {
            None
        };

        let counter_reflect =
            sum.contains("威力与被应对技能相等") || sum.contains("反弹");
        let counter_interrupt = sum.contains("打断");
        let counter_power_mult = if sum.contains("+150%") {
            2.5
        } else if sum.contains("+100%") {
            2.0
        } else if sum.contains("威力+") || counter_target.is_some() {
            1.5
        } else {
            1.0
        };

        let damage_reduction = if let Some(cap) = dr_regex().captures(sum) {
            cap.get(1)
                .and_then(|m| m.as_str().parse::<f64>().ok())
                .map(|v| (v / 100.0).clamp(0.0, 0.95))
                .unwrap_or(0.6)
        } else if macro_cat == MacroCategory::Defense {
            0.6
        } else {
            0.0
        };

        let is_switch_out = sum.contains("脱离") || sum.contains("替换");
        let is_dispel_mark = sum.contains("驱散") && sum.contains("印记");
        let is_dispel_buff =
            sum.contains("驱散") || sum.contains("洗礼") || sk.name == "晒太阳";
        let is_heal = (sum.contains("回复") && (sum.contains("生命") || sum.contains("HP")))
            || sum.contains("吸血");

        Self {
            macro_cat,
            priority,
            counter_target,
            counter_reflect,
            counter_interrupt,
            counter_power_mult,
            damage_reduction,
            is_switch_out,
            is_dispel_mark,
            is_dispel_buff,
            is_heal,
        }
    }
}

#[derive(Debug, Clone)]
struct EnemyAction {
    name: String,
    macro_cat: MacroCategory,
    priority: i32,
    counter_target: Option<MacroCategory>,
    counter_interrupt: bool,
    counter_reflect: bool,
    counter_power_mult: f64,
    damage_reduction: f64,
    dmg_pct: f64,
    is_switch: bool,
    prob: f64,
}

fn unknown_pet(name: &str) -> PetData {
    let mut base_stats = HashMap::new();
    for (k, v) in [
        ("hp", 100),
        ("atk", 90),
        ("matk", 90),
        ("def", 80),
        ("mdef", 80),
        ("spd", 90),
    ] {
        base_stats.insert(k.to_string(), v);
    }
    PetData {
        id: "unknown".to_string(),
        name: if name.is_empty() {
            "未知精灵".to_string()
        } else {
            name.to_string()
        },
        aliases: vec![],
        types: vec!["普通".to_string()],
        base_stats,
        traits: vec![],
        evo_chain: String::new(),
        notes: String::new(),
    }
}

fn unknown_skill(slot: &SkillSlotState) -> SkillData {
    let name = if !slot.name.is_empty() {
        slot.name.clone()
    } else if !slot.raw_name.is_empty() {
        slot.raw_name.clone()
    } else {
        format!("技能{}", slot.slot)
    };
    SkillData {
        name,
        aliases: vec![],
        skill_type: "普通".to_string(),
        category: if slot.live_power.is_some() {
            "魔法".to_string()
        } else {
            "状态".to_string()
        },
        cost: slot.cost.unwrap_or(1),
        power: slot.live_power,
        priority: 0,
        hits: 1,
        tags: vec![],
        effect_summary: String::new(),
    }
}

pub struct TacticalAdvisor;

impl TacticalAdvisor {
    pub fn analyze(
        kb: &KnowledgeBase,
        state: &BattleState,
        rois: &RoiConfig,
        user_team: Option<&UserTeamConfig>,
        sim_runtime: Option<&SimRuntime>,
    ) -> (BattleAdvice, Vec<HudBadge>) {
        let self_name_raw = if !state.self_unit.name.is_empty() {
            &state.self_unit.name
        } else {
            &state.self_unit.raw_name
        };
        let enemy_name_raw = if !state.enemy_unit.name.is_empty() {
            &state.enemy_unit.name
        } else {
            &state.enemy_unit.raw_name
        };

        let self_pet = kb
            .get_pet(self_name_raw)
            .cloned()
            .unwrap_or_else(|| unknown_pet(self_name_raw));
        let enemy_pet = kb
            .get_pet(enemy_name_raw)
            .cloned()
            .unwrap_or_else(|| unknown_pet(enemy_name_raw));

        let level = if state.self_unit.level > 0 {
            state.self_unit.level
        } else {
            60
        };
        let enemy_level = if state.enemy_unit.level > 0 {
            state.enemy_unit.level
        } else {
            60
        };

        let active_build = user_team.and_then(|team| {
            team.slots.iter().find(|s| {
                kb.match_pet(&s.pet_name)
                    .map(|canon| canon == self_pet.name)
                    .unwrap_or(false)
            })
        });

        let is_rand_nature = active_build
            .map(|b| is_random_nature(&b.nature))
            .unwrap_or(false);

        let (self_nat, self_iv) = if let Some(b) = active_build {
            (nature_multipliers(&b.nature), ivs_from_list(&b.ivs))
        } else {
            let mut n = HashMap::new();
            n.insert("spd", 1.2);
            let mut iv = HashMap::new();
            iv.insert("hp", 10);
            iv.insert("matk", 10);
            iv.insert("spd", 10);
            (n, iv)
        };

        let hp_override = state
            .self_unit
            .hp_max
            .or_else(|| active_build.and_then(|b| b.hp_max_override));

        let self_stats = estimate_stats(
            &self_pet,
            level,
            Some(&self_nat),
            Some(&self_iv),
            hp_override,
        );

        let mut enemy_iv = HashMap::new();
        enemy_iv.insert("hp", 10);
        enemy_iv.insert("atk", 10);
        enemy_iv.insert("matk", 10);
        enemy_iv.insert("spd", 10);
        let enemy_stats = estimate_stats(&enemy_pet, enemy_level, None, Some(&enemy_iv), None);

        let self_hp_max = self_stats["hp"].max(1);
        let self_hp_cur = state.self_unit.hp_current.unwrap_or(self_hp_max);
        let self_hp_pct = (self_hp_cur as f64 / self_hp_max as f64) * 100.0;
        let enemy_hp_pct = state.enemy_unit.hp_percent.unwrap_or(100.0);
        let enemy_hp_cur = (enemy_stats["hp"] as f64 * (enemy_hp_pct / 100.0)).round() as i32;

        let enemy_spd_range = state
            .enemy_exact_speed_range
            .unwrap_or_else(|| estimate_speed_range(&enemy_pet, enemy_level));
        let exact_self_spd = state
            .self_exact_speed
            .or_else(|| active_build.and_then(|b| b.exact_speed));
        let self_spd = exact_self_spd.unwrap_or(self_stats["spd"]);
        let speed_comparison = if exact_self_spd.is_some() {
            if self_spd > enemy_spd_range.1 {
                format!(
                    "⚡实测稳先手（我方 {} vs 敌方 {}~{}）",
                    self_spd, enemy_spd_range.0, enemy_spd_range.1
                )
            } else if self_spd < enemy_spd_range.0 {
                format!(
                    "⚡实测后手（我方 {} vs 敌方 {}~{}）",
                    self_spd, enemy_spd_range.0, enemy_spd_range.1
                )
            } else {
                format!(
                    "⚡实测速线博弈（我方 {} vs 敌方 {}~{}）",
                    self_spd, enemy_spd_range.0, enemy_spd_range.1
                )
            }
        } else if is_rand_nature {
            let self_spd_range = estimate_speed_range(&self_pet, level);
            if self_spd_range.0 > enemy_spd_range.1 {
                format!(
                    "随机性格仍稳先手（{}~{} vs 敌方 {}~{} · 点「速度对比」可锁定实测速）",
                    self_spd_range.0, self_spd_range.1, enemy_spd_range.0, enemy_spd_range.1
                )
            } else if self_spd_range.1 < enemy_spd_range.0 {
                format!(
                    "随机性格偏后手（{}~{} vs 敌方 {}~{} · 点「速度对比」可锁定实测速）",
                    self_spd_range.0, self_spd_range.1, enemy_spd_range.0, enemy_spd_range.1
                )
            } else {
                format!(
                    "随机性格速度区间（我方 {}~{} vs 敌方 {}~{} · 点「速度对比」可锁定实测速）",
                    self_spd_range.0, self_spd_range.1, enemy_spd_range.0, enemy_spd_range.1
                )
            }
        } else if self_spd > enemy_spd_range.1 {
            format!(
                "我方明显先手（{} vs 敌方 {}~{}）",
                self_spd, enemy_spd_range.0, enemy_spd_range.1
            )
        } else if self_spd < enemy_spd_range.0 {
            format!(
                "我方后手劣势（{} vs 敌方 {}~{}）",
                self_spd, enemy_spd_range.0, enemy_spd_range.1
            )
        } else {
            format!(
                "同速/性格博弈区（{} vs 敌方 {}~{}）",
                self_spd, enemy_spd_range.0, enemy_spd_range.1
            )
        };

        let mut matchup_notes = Vec::new();
        let mut self_disadvantaged = false;
        let mut enemy_disadvantaged = false;
        for t in &self_pet.types {
            let m = kb.type_multiplier(t, &enemy_pet.types);
            if m >= 2.0 {
                enemy_disadvantaged = true;
                matchup_notes.push(format!(
                    "我方[{t}]本系技能 {m}x 克制敌方{}",
                    enemy_pet.types.join("/")
                ));
            } else if m <= 0.5 {
                matchup_notes.push(format!("我方[{t}]技能被敌方抵抗（{m}x）"));
            }
        }
        for t in &enemy_pet.types {
            let m = kb.type_multiplier(t, &self_pet.types);
            if m >= 2.0 {
                self_disadvantaged = true;
                matchup_notes.push(format!("警惕：敌方[{t}]本系技能对我方 {m}x 克制"));
            }
        }
        if matchup_notes.is_empty() {
            matchup_notes.push("双方属性基本均势，胜负关键在速度线、能量与连击/防御博弈".to_string());
        }

        let inferred_sets = kb.infer_enemy_sets(&enemy_pet.name, &state.enemy_observed_skills);
        let enemy_top_threats = Self::compute_enemy_threats(
            kb,
            &enemy_pet,
            &self_pet,
            &enemy_stats,
            &self_stats,
            self_hp_cur,
            state.enemy_unit.energy,
            &inferred_sets,
        );

        let self_energy = state.self_unit.energy.unwrap_or(10);
        let enemy_energy = state.enemy_unit.energy.unwrap_or(10);

        let enemy_actions = Self::build_enemy_action_distribution(
            kb,
            &enemy_pet,
            &self_pet,
            &enemy_stats,
            &self_stats,
            self_hp_cur,
            self_hp_pct,
            enemy_hp_pct,
            enemy_energy,
            state.enemy_defense_on_cd,
            enemy_disadvantaged,
            &inferred_sets,
            &enemy_top_threats,
        );

        // Best Turn-2 follow-up attack power estimate for Expectimax lookahead
        let valid_skills: Vec<&SkillSlotState> = state
            .self_skills
            .iter()
            .filter(|slot| !slot.name.trim().is_empty() || !slot.raw_name.trim().is_empty())
            .collect();

        let best_t2_dmg_pct = valid_skills
            .iter()
            .filter_map(|slot| {
                let lookup = if !slot.name.is_empty() {
                    &slot.name
                } else {
                    &slot.raw_name
                };
                let sk = kb
                    .get_skill(lookup)
                    .cloned()
                    .unwrap_or_else(|| unknown_skill(slot));
                let cost = slot.cost.unwrap_or(sk.cost);
                if cost > (self_energy + 2).min(10) {
                    return None;
                }
                let live_power = slot.live_power.or(sk.power);
                calculate_damage(
                    &self_pet,
                    &enemy_pet,
                    &sk,
                    live_power,
                    level,
                    kb,
                    &self_stats,
                    &enemy_stats,
                    Some(enemy_hp_cur),
                )
                .map(|d| (d.min_pct + d.max_pct) * 0.5)
            })
            .fold(0.0_f64, f64::max);

        let evals: Vec<SkillEvaluation> = if matches!(
            state.scene,
            BattleScene::EnemyFainted | BattleScene::ForcedSwitch | BattleScene::SwitchMenu
        ) {
            Vec::new()
        } else {
            let mut list: Vec<SkillEvaluation> = valid_skills
                .iter()
                .map(|slot| {
                    Self::evaluate_skill_expectimax(
                        kb,
                        slot,
                        &self_pet,
                        &enemy_pet,
                        level,
                        &self_stats,
                        &enemy_stats,
                        self_hp_pct,
                        enemy_hp_cur,
                        enemy_hp_pct,
                        self_energy,
                        self_spd,
                        enemy_spd_range,
                        best_t2_dmg_pct,
                        state.enemy_defense_on_cd,
                        &enemy_actions,
                    )
                })
                .collect();
            list.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            list
        };

        let switch_recommendations = Self::compute_switch_recommendations(
            kb,
            &self_pet,
            &enemy_pet,
            enemy_spd_range,
            &inferred_sets,
            user_team,
            &state.self_fainted_pets,
        );

        let mut tactical_notes = Self::build_tactical_notes(
            state,
            &enemy_actions,
            self_disadvantaged,
            &inferred_sets,
            &evals,
        );

        let mut kill_line = Some(KillLineInfo {
            enemy_phys_power_needed: reverse_kill_display_power(
                enemy_hp_cur,
                self_stats["atk"],
                enemy_stats["def"],
                level,
            ),
            enemy_magic_power_needed: reverse_kill_display_power(
                enemy_hp_cur,
                self_stats["matk"],
                enemy_stats["mdef"],
                level,
            ),
            self_phys_power_needed: reverse_kill_display_power(
                self_hp_cur,
                enemy_stats["atk"],
                self_stats["def"],
                enemy_level,
            ),
            self_magic_power_needed: reverse_kill_display_power(
                self_hp_cur,
                enemy_stats["matk"],
                self_stats["mdef"],
                enemy_level,
            ),
        });

        let enemy_counter_pool = Self::compute_enemy_counter_pool(
            kb,
            &enemy_pet.name,
            &state.enemy_observed_skills,
            &inferred_sets,
        );

        let wish_bloodline = active_build
            .and_then(|b| {
                let bl = b.bloodline.trim();
                if bl.is_empty() {
                    None
                } else {
                    Some(bl.to_string())
                }
            })
            .or_else(|| self_pet.types.first().cloned())
            .unwrap_or_else(|| "普通".to_string());

        let p1_uses_evo = user_team
            .map(|t| {
                t.slots.iter().any(|s| {
                    s.is_boss_form
                        && roco_sim::data::SimDatabase::can_use_evolution_power(&s.pet_name)
                })
            })
            .unwrap_or(false);

        let mut wish_impact = if p1_uses_evo {
            tactical_notes.insert(
                0,
                "⚡ 当前阵容启用「进化之力」首领血脉（不可使用愿力冲击）".to_string(),
            );
            None
        } else {
            Self::compute_wish_impact_preview(
                kb,
                &self_pet,
                &enemy_pet,
                &wish_bloodline,
                level,
                &self_stats,
                &enemy_stats,
                enemy_hp_cur,
            )
        };

        let fallback_team = UserTeamConfig {
            team_name: "单宠即时推演".to_string(),
            slots: vec![],
        };
        let sim_advice = if state.scene == BattleScene::EnemyFainted {
            None
        } else {
            sim_runtime.and_then(|rt| {
                rt.evaluate_live_battle(state, user_team.unwrap_or(&fallback_team), &inferred_sets)
            })
        };

        let self_alive = 6u8.saturating_sub(state.self_fainted_count);
        let enemy_alive = 6u8.saturating_sub(state.enemy_fainted_count);

        if state.speed_compare.is_some() {
            tactical_notes.insert(
                0,
                "⚡ 已自动读取「速度对比」并锁定本局实测速度".to_string(),
            );
        }

        let summary = match state.scene {
            BattleScene::EnemyFainted => {
                kill_line = None;
                wish_impact = None;
                let alive_revealed: Vec<String> = state
                    .enemy_revealed_pets
                    .iter()
                    .filter(|p| {
                        !state
                            .enemy_fainted_pets
                            .iter()
                            .any(|fp| fp == *p || kb.match_pet(fp).as_deref() == Some(p.as_str()))
                    })
                    .cloned()
                    .collect();
                if !alive_revealed.is_empty() {
                    tactical_notes.insert(
                        0,
                        format!("敌方仍存活已揭露精灵：{}", alive_revealed.join("、")),
                    );
                }
                format!(
                    "💀 敌方 [{}] 已阵亡（敌方剩 {}/6）· 等待对方派宠上场",
                    enemy_pet.name, enemy_alive
                )
            }
            BattleScene::ForcedSwitch => {
                if let Some(top_sw) = switch_recommendations.first() {
                    format!(
                        "💀 [{}] 已阵亡（我方剩 {}/6）· 强制换宠首推 [{}]（{}）",
                        self_pet.name, self_alive, top_sw.pet_name, top_sw.reason
                    )
                } else {
                    format!(
                        "💀 [{}] 已阵亡（我方剩 {}/6）· 请选择存活替补上场",
                        self_pet.name, self_alive
                    )
                }
            }
            BattleScene::SwitchMenu => {
                if let Some(top_sw) = switch_recommendations.first() {
                    format!(
                        "🔄 换宠联防（我方剩 {}/6）· 首推 [{}]（{}）",
                        self_alive, top_sw.pet_name, top_sw.reason
                    )
                } else {
                    format!("🔄 换宠联防中（我方剩 {}/6）· 暂无可用存活替补", self_alive)
                }
            }
            _ => {
                if let Some(best) = evals.first().filter(|e| e.affordable) {
                    if self_disadvantaged {
                        if let Some(top_sw) =
                            switch_recommendations.first().filter(|s| s.score >= 65.0)
                        {
                            format!(
                                "对位劣势！可切 [{}] 联防（{}），或出 [{}] {}",
                                top_sw.pet_name, top_sw.reason, best.slot, best.name
                            )
                        } else {
                            format!(
                                "首推 [{}] {}（耗能 {}）：{}",
                                best.slot, best.name, best.cost, best.reason
                            )
                        }
                    } else {
                        format!(
                            "首推 [{}] {}（耗能 {}）：{}",
                            best.slot, best.name, best.cost, best.reason
                        )
                    }
                } else if state.speed_compare.is_some() {
                    format!(
                        "⚡ 已锁定速度对比（{speed_comparison}），收起弹窗即可出招"
                    )
                } else {
                    "当前能量不足或技能未完整识别，建议聚能或观察敌方动作。".to_string()
                }
            }
        };

        let hud_badges = Self::build_hud_badges(
            state,
            &evals,
            &speed_comparison,
            &inferred_sets,
            &switch_recommendations,
            &tactical_notes,
            kill_line.as_ref(),
            sim_advice.as_ref(),
            self_disadvantaged,
            &summary,
            rois,
        );

        let advice = BattleAdvice {
            self_name: self_pet.name,
            self_types: self_pet.types,
            enemy_name: enemy_pet.name,
            enemy_types: enemy_pet.types,
            speed_comparison,
            self_speed_est: self_spd,
            enemy_speed_range: enemy_spd_range,
            matchup_notes,
            inferred_sets,
            enemy_top_threats,
            skill_evaluations: evals,
            switch_recommendations,
            tactical_notes,
            kill_line,
            enemy_counter_pool,
            wish_impact,
            sim_advice,
            summary,
        };

        (advice, hud_badges)
    }

    fn compute_enemy_counter_pool(
        kb: &KnowledgeBase,
        enemy_name: &str,
        observed_skills: &[String],
        inferred_sets: &[InferredSet],
    ) -> Vec<EnemyCounterSkill> {
        let mut candidate_names: Vec<String> = Vec::new();
        for s in observed_skills {
            if !candidate_names.contains(s) {
                candidate_names.push(s.clone());
            }
        }
        for set in inferred_sets.iter().take(2) {
            for s in &set.skills {
                if !candidate_names.contains(s) {
                    candidate_names.push(s.clone());
                }
            }
        }
        if let Some(pool) = kb.pet_learnsets.get(enemy_name) {
            for s in pool {
                if !candidate_names.contains(s) {
                    candidate_names.push(s.clone());
                }
            }
        }

        let mut out = Vec::new();
        for sname in candidate_names {
            let Some(sk) = kb.get_skill(&sname) else {
                continue;
            };
            let is_def_or_counter = sk.category == "防御"
                || sk.tags.iter().any(|t| t == "defense")
                || sk.effect_summary.contains("应对")
                || sk.name == "当头棒喝";
            if !is_def_or_counter {
                continue;
            }
            let is_observed = observed_skills.iter().any(|o| o == &sk.name);
            out.push(EnemyCounterSkill {
                name: sk.name.clone(),
                category: sk.category.clone(),
                cost: sk.cost,
                effect_summary: sk.effect_summary.clone(),
                is_observed,
            });
        }

        out.sort_by(|a, b| {
            b.is_observed
                .cmp(&a.is_observed)
                .then_with(|| (b.category == "防御").cmp(&(a.category == "防御")))
                .then_with(|| a.cost.cmp(&b.cost))
                .then_with(|| a.name.cmp(&b.name))
        });
        out.truncate(6);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_wish_impact_preview(
        kb: &KnowledgeBase,
        self_pet: &PetData,
        enemy_pet: &PetData,
        bloodline: &str,
        level: i32,
        self_stats: &HashMap<String, i32>,
        enemy_stats: &HashMap<String, i32>,
        enemy_hp_cur: i32,
    ) -> Option<WishImpactPreview> {
        let is_phys = self_stats.get("atk").copied().unwrap_or(0)
            >= self_stats.get("matk").copied().unwrap_or(0);
        let category = if is_phys {
            "物理".to_string()
        } else {
            "魔法".to_string()
        };

        let make_virtual = |power: i32| SkillData {
            name: "愿力冲击".to_string(),
            aliases: vec![],
            skill_type: bloodline.to_string(),
            category: category.clone(),
            cost: 2,
            power: Some(power),
            priority: 0,
            hits: 1,
            tags: vec![],
            effect_summary: String::new(),
        };

        let base_est = calculate_damage(
            self_pet,
            enemy_pet,
            &make_virtual(80),
            None,
            level,
            kb,
            self_stats,
            enemy_stats,
            Some(enemy_hp_cur),
        )?;
        let counter_est = calculate_damage(
            self_pet,
            enemy_pet,
            &make_virtual(200),
            None,
            level,
            kb,
            self_stats,
            enemy_stats,
            Some(enemy_hp_cur),
        )?;

        Some(WishImpactPreview {
            bloodline: bloodline.to_string(),
            category,
            type_mult: base_est.type_mult,
            base_min_pct: base_est.min_pct,
            base_max_pct: base_est.max_pct,
            counter_min_pct: counter_est.min_pct,
            counter_max_pct: counter_est.max_pct,
            counter_can_ko: counter_est.is_ko_possible,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_enemy_action_distribution(
        kb: &KnowledgeBase,
        enemy_pet: &PetData,
        self_pet: &PetData,
        enemy_stats: &HashMap<String, i32>,
        self_stats: &HashMap<String, i32>,
        self_hp_cur: i32,
        self_hp_pct: f64,
        enemy_hp_pct: f64,
        enemy_energy: i32,
        enemy_defense_on_cd: bool,
        enemy_disadvantaged: bool,
        inferred_sets: &[InferredSet],
        threats: &[EnemyThreat],
    ) -> Vec<EnemyAction> {
        let mut actions = Vec::new();
        let mut seen = Vec::new();

        // 1. Add top affordable attacking threats
        for t in threats.iter().take(2) {
            if !t.usable_now {
                continue;
            }
            if let Some(sk) = kb.get_skill(&t.skill) {
                let mech = SkillMechanics::from_skill(sk);
                let mid_pct = (t.min_pct + t.max_pct) * 0.5;
                let mut w = 2.5 + (mid_pct / 25.0);
                if t.is_ko_possible {
                    w += 3.5;
                }
                if enemy_defense_on_cd {
                    w *= 1.25;
                }
                seen.push(sk.name.clone());
                actions.push(EnemyAction {
                    name: sk.name.clone(),
                    macro_cat: MacroCategory::Attack,
                    priority: mech.priority,
                    counter_target: mech.counter_target,
                    counter_interrupt: mech.counter_interrupt,
                    counter_reflect: mech.counter_reflect,
                    counter_power_mult: mech.counter_power_mult,
                    damage_reduction: 0.0,
                    dmg_pct: mid_pct,
                    is_switch: false,
                    prob: w,
                });
            }
        }

        // 2. Scan inferred sets for Defense and Status options
        let mut added_defense = false;
        let mut added_status = false;
        for set in inferred_sets.iter().take(2) {
            for sk_name in &set.skills {
                if seen.contains(sk_name) {
                    continue;
                }
                let Some(sk) = kb.get_skill(sk_name) else {
                    continue;
                };
                if sk.cost > enemy_energy {
                    continue;
                }
                let mech = SkillMechanics::from_skill(sk);
                if mech.macro_cat == MacroCategory::Defense && !added_defense {
                    added_defense = true;
                    // When defense is on cooldown, enemy cannot use defense!
                    let w = if enemy_defense_on_cd {
                        0.0
                    } else if enemy_hp_pct < 55.0 || enemy_disadvantaged {
                        2.6
                    } else if mech.counter_target == Some(MacroCategory::Attack) {
                        2.1
                    } else {
                        1.5
                    };
                    if w > 0.0 {
                        seen.push(sk.name.clone());
                        actions.push(EnemyAction {
                            name: sk.name.clone(),
                            macro_cat: MacroCategory::Defense,
                            priority: mech.priority,
                            counter_target: mech.counter_target,
                            counter_interrupt: mech.counter_interrupt,
                            counter_reflect: mech.counter_reflect,
                            counter_power_mult: mech.counter_power_mult,
                            damage_reduction: mech.damage_reduction,
                            dmg_pct: 0.0,
                            is_switch: false,
                            prob: w,
                        });
                    }
                } else if mech.macro_cat == MacroCategory::Status && !added_status {
                    added_status = true;
                    let w = if enemy_hp_pct >= 65.0 && self_hp_pct >= 50.0 {
                        2.0
                    } else {
                        1.1
                    };
                    seen.push(sk.name.clone());
                    actions.push(EnemyAction {
                        name: sk.name.clone(),
                        macro_cat: MacroCategory::Status,
                        priority: mech.priority,
                        counter_target: mech.counter_target,
                        counter_interrupt: mech.counter_interrupt,
                        counter_reflect: mech.counter_reflect,
                        counter_power_mult: mech.counter_power_mult,
                        damage_reduction: 0.0,
                        dmg_pct: 0.0,
                        is_switch: false,
                        prob: w,
                    });
                }
            }
        }

        // Ensure at least one representative attack if threats list was empty (e.g. low energy fallback)
        if !actions
            .iter()
            .any(|a| a.macro_cat == MacroCategory::Attack)
        {
            if let Some(fallback_sk) = inferred_sets
                .first()
                .and_then(|s| s.skills.iter().find_map(|n| kb.get_skill(n)))
                .filter(|sk| matches!(sk.category.as_str(), "物理" | "魔法") && sk.cost <= enemy_energy)
            {
                let dmg_pct = calculate_damage(
                    enemy_pet,
                    self_pet,
                    fallback_sk,
                    None,
                    60,
                    kb,
                    enemy_stats,
                    self_stats,
                    Some(self_hp_cur),
                )
                .map(|d| (d.min_pct + d.max_pct) * 0.5)
                .unwrap_or(20.0);
                let mech = SkillMechanics::from_skill(fallback_sk);
                actions.push(EnemyAction {
                    name: fallback_sk.name.clone(),
                    macro_cat: MacroCategory::Attack,
                    priority: mech.priority,
                    counter_target: mech.counter_target,
                    counter_interrupt: mech.counter_interrupt,
                    counter_reflect: mech.counter_reflect,
                    counter_power_mult: mech.counter_power_mult,
                    damage_reduction: 0.0,
                    dmg_pct,
                    is_switch: false,
                    prob: 2.5,
                });
            }
        }

        // 3. Switch / Gather Energy action
        let sw_weight = if enemy_energy <= 1 {
            3.2
        } else if enemy_disadvantaged {
            2.2
        } else {
            0.8
        };
        actions.push(EnemyAction {
            name: if enemy_disadvantaged {
                "换宠联防".to_string()
            } else {
                "聚能/换宠".to_string()
            },
            macro_cat: MacroCategory::SwitchOrGather,
            priority: 0,
            counter_target: None,
            counter_interrupt: false,
            counter_reflect: false,
            counter_power_mult: 1.0,
            damage_reduction: 0.0,
            dmg_pct: 0.0,
            is_switch: enemy_disadvantaged,
            prob: sw_weight,
        });

        let total: f64 = actions.iter().map(|a| a.prob).sum();
        if total > 0.0 {
            for a in &mut actions {
                a.prob /= total;
            }
        }
        actions
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_pair_expectimax(
        self_sk: &SkillData,
        self_mech: &SkillMechanics,
        self_dmg: Option<&DamageEstimate>,
        self_hp_pct: f64,
        enemy_hp_pct: f64,
        self_energy: i32,
        self_cost: i32,
        self_spd: i32,
        enemy_spd_range: (i32, i32),
        best_t2_dmg_pct: f64,
        enemy_action: &EnemyAction,
    ) -> f64 {
        let base_self_dmg_pct = self_dmg
            .map(|d| (d.min_pct + d.max_pct) * 0.5)
            .unwrap_or(0.0);

        let self_counter_hit = self_mech.counter_target == Some(enemy_action.macro_cat);
        let enemy_counter_hit = enemy_action.counter_target == Some(self_mech.macro_cat);

        // Determine 4-tier turn order probability: p_self_first in [0.0, 1.0]
        let p_self_first: f64 = if enemy_action.is_switch {
            // Tier 1: Switch happens at absolute priority
            0.0
        } else if self_counter_hit && !enemy_counter_hit {
            // Tier 2: Counter success guarantees first move
            1.0
        } else if enemy_counter_hit && !self_counter_hit {
            0.0
        } else if self_mech.priority != enemy_action.priority {
            // Tier 3: Skill priority modifier
            if self_mech.priority > enemy_action.priority {
                1.0
            } else {
                0.0
            }
        } else if self_spd > enemy_spd_range.1 {
            // Tier 4: Speed stat
            1.0
        } else if self_spd < enemy_spd_range.0 {
            0.0
        } else {
            0.5
        };

        // Effective Turn-1 damage dealt by self
        let mut eff_self_dmg = base_self_dmg_pct;
        if self_counter_hit {
            if self_mech.counter_reflect {
                // Counter attack like 听桥: deals counter damage scaled to enemy attack power
                eff_self_dmg = eff_self_dmg.max(enemy_action.dmg_pct.max(35.0));
            } else if base_self_dmg_pct > 0.0 {
                eff_self_dmg *= self_mech.counter_power_mult;
            }
        }
        if enemy_action.is_switch {
            // Incoming bench pet likely resists or absorbs part of the hit
            eff_self_dmg *= 0.72;
        }
        if enemy_action.macro_cat == MacroCategory::Defense {
            eff_self_dmg *= 1.0 - enemy_action.damage_reduction;
        }
        if enemy_counter_hit && enemy_action.counter_interrupt && self_mech.macro_cat != MacroCategory::Defense {
            eff_self_dmg = 0.0;
        }

        // Effective Turn-1 damage dealt by enemy
        let mut eff_enemy_dmg = enemy_action.dmg_pct;
        if enemy_counter_hit {
            if enemy_action.counter_reflect && self_mech.macro_cat == MacroCategory::Attack {
                eff_enemy_dmg = eff_enemy_dmg.max(base_self_dmg_pct * 0.9);
            } else if eff_enemy_dmg > 0.0 {
                eff_enemy_dmg *= enemy_action.counter_power_mult;
            }
        }
        if self_mech.macro_cat == MacroCategory::Defense {
            eff_enemy_dmg *= 1.0 - self_mech.damage_reduction;
        }
        if self_counter_hit && self_mech.counter_interrupt {
            eff_enemy_dmg = 0.0;
        }

        let self_score_branch = |self_goes_first: bool| -> f64 {
            let mut e_hp = enemy_hp_pct;
            let mut s_hp = self_hp_pct;

            if self_goes_first {
                e_hp -= eff_self_dmg;
                if e_hp > 0.0 {
                    s_hp -= eff_enemy_dmg;
                }
            } else {
                s_hp -= eff_enemy_dmg;
                if s_hp > 0.0 {
                    e_hp -= eff_self_dmg;
                }
            }

            // Heal / status / dispel / switch utility (only if surviving or acting)
            let mut utility_bonus = 0.0;
            let acted = self_goes_first || s_hp > 0.0;
            if acted {
                if self_mech.is_heal && self_hp_pct < 85.0 {
                    let heal_gain = (100.0 - self_hp_pct).min(24.0);
                    s_hp = (s_hp + heal_gain * 0.6).min(100.0);
                    utility_bonus += heal_gain * 0.45;
                }
                if self_sk.tags.iter().any(|t| t == "speed_boost") {
                    if self_spd <= enemy_spd_range.1 {
                        utility_bonus += 24.0;
                    } else {
                        utility_bonus += 6.0;
                    }
                    if self_counter_hit {
                        utility_bonus += 14.0;
                    }
                } else if self_sk.tags.iter().any(|t| t == "combo_setup") {
                    utility_bonus += if self_hp_pct >= 65.0 && enemy_hp_pct >= 60.0 {
                        24.0
                    } else {
                        8.0
                    };
                } else if self_mech.macro_cat == MacroCategory::Status {
                    utility_bonus += 12.0;
                    if self_mech.is_dispel_mark || self_mech.is_dispel_buff {
                        utility_bonus += 8.0;
                    }
                }
                if self_counter_hit {
                    utility_bonus += 22.0;
                }
                if self_mech.is_switch_out {
                    utility_bonus += 8.0;
                }
            }

            if enemy_counter_hit {
                utility_bonus -= 22.0;
            }

            // Terminal KO bonuses
            if e_hp <= 0.0 && s_hp > 0.0 {
                return 145.0 - self_cost as f64 * 2.0 + (s_hp * 0.25);
            }
            if s_hp <= 0.0 && e_hp > 0.0 {
                return -110.0 - e_hp * 0.2;
            }
            if e_hp <= 0.0 && s_hp <= 0.0 {
                return 10.0;
            }

            // Turn-2 Expectimax lookahead when both survive
            let net_hp_swing = (enemy_hp_pct - e_hp) - (self_hp_pct - s_hp) * 0.85;
            let self_en_t2 = (self_energy - self_cost + 2).min(10);
            let mut t2_bonus = 0.0;

            let can_t2_ko = self_en_t2 >= 1 && e_hp <= best_t2_dmg_pct * 0.95;
            let enemy_def_will_cd = enemy_action.macro_cat == MacroCategory::Defense;
            if can_t2_ko {
                let speed_clean = if self_spd > enemy_spd_range.1 {
                    1.0
                } else if self_spd >= enemy_spd_range.0 {
                    0.6
                } else {
                    0.3
                };
                let cd_bonus = if enemy_def_will_cd { 14.0 } else { 0.0 };
                t2_bonus += 28.0 * speed_clean + cd_bonus;
            }

            // Risk that enemy finishes self on Turn 2
            if enemy_action.dmg_pct > 0.0 && s_hp <= enemy_action.dmg_pct {
                t2_bonus -= 22.0;
            }

            net_hp_swing + utility_bonus + t2_bonus - self_cost as f64 * 3.0
        };

        if (p_self_first - 1.0).abs() < 1e-6 {
            self_score_branch(true)
        } else if p_self_first.abs() < 1e-6 {
            self_score_branch(false)
        } else {
            p_self_first * self_score_branch(true)
                + (1.0 - p_self_first) * self_score_branch(false)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_skill_expectimax(
        kb: &KnowledgeBase,
        slot_state: &SkillSlotState,
        self_pet: &PetData,
        enemy_pet: &PetData,
        level: i32,
        self_stats: &HashMap<String, i32>,
        enemy_stats: &HashMap<String, i32>,
        self_hp_pct: f64,
        enemy_hp_cur: i32,
        enemy_hp_pct: f64,
        self_energy: i32,
        self_spd: i32,
        enemy_spd_range: (i32, i32),
        best_t2_dmg_pct: f64,
        enemy_defense_on_cd: bool,
        enemy_actions: &[EnemyAction],
    ) -> SkillEvaluation {
        let lookup = if !slot_state.name.is_empty() {
            &slot_state.name
        } else {
            &slot_state.raw_name
        };
        let sk = kb
            .get_skill(lookup)
            .cloned()
            .unwrap_or_else(|| unknown_skill(slot_state));
        let cost = slot_state.cost.unwrap_or(sk.cost);
        let affordable = cost <= self_energy;
        let live_power = slot_state.live_power.or(sk.power);

        if !affordable {
            return SkillEvaluation {
                slot: slot_state.slot,
                name: sk.name,
                skill_type: sk.skill_type,
                category: sk.category,
                cost,
                live_power,
                affordable: false,
                score: -100.0,
                expected_ev: Some(-100.0),
                worst_case_score: Some(-100.0),
                type_mult: None,
                damage: None,
                reason: format!("能量不足（需要 {cost}，当前 {self_energy}）"),
            };
        }

        let mech = SkillMechanics::from_skill(&sk);
        let dmg = calculate_damage(
            self_pet,
            enemy_pet,
            &sk,
            live_power,
            level,
            kb,
            self_stats,
            enemy_stats,
            Some(enemy_hp_cur),
        );

        let mut ev = 0.0;
        let mut worst_major = f64::INFINITY;
        let mut worst_any = f64::INFINITY;
        for ea in enemy_actions {
            let payoff = Self::evaluate_pair_expectimax(
                &sk,
                &mech,
                dmg.as_ref(),
                self_hp_pct,
                enemy_hp_pct,
                self_energy,
                cost,
                self_spd,
                enemy_spd_range,
                best_t2_dmg_pct,
                ea,
            );
            ev += ea.prob * payoff;
            if ea.prob >= 0.12 && payoff < worst_major {
                worst_major = payoff;
            }
            if payoff < worst_any {
                worst_any = payoff;
            }
        }
        let worst_case = if worst_major.is_finite() {
            worst_major
        } else if worst_any.is_finite() {
            worst_any
        } else {
            ev
        };

        let mut score = 0.72 * ev + 0.28 * worst_case;
        if dmg.as_ref().is_some_and(|d| d.is_ko_guaranteed) {
            score += 35.0;
        } else if dmg.as_ref().is_some_and(|d| d.is_ko_possible) {
            score += 14.0;
        }
        if enemy_defense_on_cd && mech.macro_cat == MacroCategory::Attack {
            score += 8.0;
        }

        let ev_r = (ev * 10.0).round() / 10.0;
        let worst_r = (worst_case * 10.0).round() / 10.0;
        let score_r = (score * 10.0).round() / 10.0;

        let reason = if let Some(d) = &dmg {
            if d.is_ko_guaranteed {
                format!(
                    "必杀斩杀！{}~{}% ({}x) · EV {:+.1} / 保底 {:+.1}",
                    d.min_pct, d.max_pct, d.type_mult, ev_r, worst_r
                )
            } else if d.is_ko_possible {
                format!(
                    "高伤斩杀线 {}~{}% ({}x) · EV {:+.1} / 保底 {:+.1}",
                    d.min_pct, d.max_pct, d.type_mult, ev_r, worst_r
                )
            } else {
                let mut extras = Vec::new();
                if mech.priority > 0 {
                    extras.push(format!("先手+{}", mech.priority));
                }
                if let Some(ct) = mech.counter_target {
                    extras.push(match ct {
                        MacroCategory::Attack => "应对攻击".to_string(),
                        MacroCategory::Defense => "应对防御".to_string(),
                        MacroCategory::Status => "应对状态".to_string(),
                        MacroCategory::SwitchOrGather => String::new(),
                    });
                }
                if enemy_defense_on_cd {
                    extras.push("敌方防御CD".to_string());
                }
                let tag_str = if extras.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", extras.join("/"))
                };
                format!(
                    "预估 {}~{}% ({}x){tag_str} · EV {:+.1} / 保底 {:+.1}",
                    d.min_pct, d.max_pct, d.type_mult, ev_r, worst_r
                )
            }
        } else if mech.macro_cat == MacroCategory::Defense {
            let ct_note = match mech.counter_target {
                Some(MacroCategory::Attack) => "应对攻击必先手反制",
                Some(MacroCategory::Status) => "应对状态必先手",
                _ => "减伤防爆发/保血线",
            };
            format!("{ct_note} · EV {:+.1} / 保底 {:+.1}", ev_r, worst_r)
        } else if sk.tags.iter().any(|t| t == "speed_boost") {
            let spd_note = if self_spd <= enemy_spd_range.1 {
                "抢先手权/防抓防御"
            } else {
                "巩固速度优势"
            };
            format!("{spd_note} · EV {:+.1} / 保底 {:+.1}", ev_r, worst_r)
        } else {
            let base_desc = if sk.effect_summary.is_empty() {
                "功能性状态技"
            } else {
                &sk.effect_summary
            };
            format!("{base_desc} · EV {:+.1} / 保底 {:+.1}", ev_r, worst_r)
        };

        SkillEvaluation {
            slot: slot_state.slot,
            name: sk.name,
            skill_type: sk.skill_type,
            category: sk.category,
            cost,
            live_power,
            affordable: true,
            score: score_r,
            expected_ev: Some(ev_r),
            worst_case_score: Some(worst_r),
            type_mult: dmg.as_ref().map(|d| d.type_mult),
            damage: dmg,
            reason,
        }
    }

    fn build_tactical_notes(
        state: &BattleState,
        enemy_actions: &[EnemyAction],
        self_disadvantaged: bool,
        inferred_sets: &[InferredSet],
        evals: &[SkillEvaluation],
    ) -> Vec<String> {
        let mut notes = Vec::new();
        if state.enemy_defense_on_cd {
            notes.push("敌方上回合已交防御技能，本回合处于防御 CD 空窗期，可优先高伤输出或强化。".to_string());
        } else if let Some(def_act) = enemy_actions
            .iter()
            .find(|a| a.macro_cat == MacroCategory::Defense && a.prob >= 0.15)
        {
            let warn = if def_act.counter_target == Some(MacroCategory::Attack) {
                format!(
                    "警惕：敌方可能留有 [{}]（应对攻击反击，概率约 {:.0}%），可用高收益状态技或联防试探。",
                    def_act.name,
                    def_act.prob * 100.0
                )
            } else {
                format!(
                    "敌方尚未交防御，警惕 [{}]（约 {:.0}% 概率减伤拖回合）。",
                    def_act.name,
                    def_act.prob * 100.0
                )
            };
            notes.push(warn);
        }

        if enemy_actions
            .iter()
            .any(|a| a.counter_target == Some(MacroCategory::Status) && a.counter_interrupt)
        {
            notes.push("警惕敌方带有应对状态打断技（如截拳/抓状态），盲目强化易被打断。".to_string());
        }

        if self_disadvantaged {
            notes.push("属性劣势局：优先考虑联防换宠（绝对先手）或利用「愿力强化」逆属性打击。".to_string());
        }

        if let Some(top_ev) = evals.first().filter(|e| e.affordable) {
            if let (Some(ev), Some(worst)) = (top_ev.expected_ev, top_ev.worst_case_score) {
                if ev - worst >= 70.0 {
                    notes.push(format!(
                        "风险提示：[{}] 期望高但被反制风险大（EV {:+.1} vs 保底 {:+.1}），注意防应对。",
                        top_ev.name, ev, worst
                    ));
                }
            }
        }

        if notes.is_empty() && !inferred_sets.is_empty() {
            notes.push("建议结合「敌方已暴露技能」收敛博弈矩阵权重，优先打高保底收益招式。".to_string());
        }
        notes
    }

    fn compute_switch_recommendations(
        kb: &KnowledgeBase,
        active_self: &PetData,
        enemy_pet: &PetData,
        enemy_spd_range: (i32, i32),
        inferred_sets: &[InferredSet],
        user_team: Option<&UserTeamConfig>,
        fainted_self_pets: &[String],
    ) -> Vec<SwitchCandidate> {
        let Some(team) = user_team else {
            return Vec::new();
        };

        let has_switch_punish = inferred_sets
            .iter()
            .take(2)
            .any(|s| s.skills.iter().any(|sk| sk == "当头棒喝"));
        let enemy_spd_mid = (enemy_spd_range.0 + enemy_spd_range.1) / 2;

        let mut candidates = Vec::new();
        for slot in &team.slots {
            let Some(pet) = kb.get_pet(&slot.pet_name) else {
                continue;
            };
            if pet.name == active_self.name {
                continue;
            }
            if fainted_self_pets
                .iter()
                .any(|fp| fp == &pet.name || kb.match_pet(fp).as_deref() == Some(pet.name.as_str()))
            {
                continue;
            }
            let nat = nature_multipliers(&slot.nature);
            let ivs = ivs_from_list(&slot.ivs);
            let stats = estimate_stats(pet, 60, Some(&nat), Some(&ivs), None);
            let spd = slot.exact_speed.unwrap_or(stats["spd"]);

            // Defensive mult: worst multiplier taken from enemy STAB types
            let def_mult = enemy_pet
                .types
                .iter()
                .map(|et| kb.type_multiplier(et, &pet.types))
                .fold(0.0_f64, f64::max);

            // Offensive mult: best multiplier dealt by candidate's STAB types
            let off_mult = pet
                .types
                .iter()
                .map(|st| kb.type_multiplier(st, &enemy_pet.types))
                .fold(0.0_f64, f64::max);

            let mut score: f64 = 40.0;
            if def_mult <= 0.25 {
                score += 42.0;
            } else if def_mult <= 0.5 {
                score += 32.0;
            } else if def_mult >= 3.0 {
                score -= 36.0;
            } else if def_mult >= 2.0 {
                score -= 28.0;
            }
            if off_mult >= 3.0 {
                score += 34.0;
            } else if off_mult >= 2.0 {
                score += 26.0;
            } else if off_mult <= 0.5 {
                score -= 12.0;
            }
            if spd > enemy_spd_mid {
                score += 10.0;
            }
            if has_switch_punish {
                score -= 12.0;
            }

            let mut reasons = Vec::new();
            if def_mult <= 0.5 {
                reasons.push(format!("抗敌本系({def_mult}x)"));
            } else if def_mult >= 2.0 {
                reasons.push(format!("易被克制({def_mult}x)"));
            }
            if off_mult >= 2.0 {
                reasons.push(format!("本系{off_mult}x反打"));
            }
            if spd > enemy_spd_mid {
                reasons.push(format!("先手({spd})"));
            }
            if has_switch_punish {
                reasons.push("⚠️防当头棒喝".to_string());
            }
            if reasons.is_empty() {
                reasons.push("均势换防过渡".to_string());
            }

            candidates.push(SwitchCandidate {
                pet_name: pet.name.clone(),
                types: pet.types.clone(),
                defensive_mult: def_mult,
                offensive_mult: off_mult,
                speed_est: spd,
                score: (score * 10.0).round() / 10.0,
                reason: reasons.join(" · "),
            });
        }

        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        candidates
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_enemy_threats(
        kb: &KnowledgeBase,
        enemy_pet: &PetData,
        self_pet: &PetData,
        enemy_stats: &HashMap<String, i32>,
        self_stats: &HashMap<String, i32>,
        self_hp_cur: i32,
        enemy_energy: Option<i32>,
        inferred_sets: &[InferredSet],
    ) -> Vec<EnemyThreat> {
        let mut candidate_skills = Vec::new();
        for s in inferred_sets.iter().take(2) {
            for sk in &s.skills {
                if !candidate_skills.contains(sk) {
                    candidate_skills.push(sk.clone());
                }
            }
        }
        let mut threats = Vec::new();
        for sk_name in candidate_skills {
            let Some(sk) = kb.get_skill(&sk_name) else {
                continue;
            };
            if !matches!(sk.category.as_str(), "物理" | "魔法") {
                continue;
            }
            let Some(dmg) = calculate_damage(
                enemy_pet,
                self_pet,
                sk,
                None,
                60,
                kb,
                enemy_stats,
                self_stats,
                Some(self_hp_cur),
            ) else {
                continue;
            };
            let usable_now = enemy_energy.map_or(true, |en| sk.cost <= en);
            threats.push(EnemyThreat {
                skill: sk.name.clone(),
                skill_type: sk.skill_type.clone(),
                cost: sk.cost,
                usable_now,
                min_dmg: dmg.min_dmg,
                max_dmg: dmg.max_dmg,
                min_pct: dmg.min_pct,
                max_pct: dmg.max_pct,
                type_mult: dmg.type_mult,
                is_ko_possible: dmg.is_ko_possible,
            });
        }
        threats.sort_by(|a, b| {
            b.usable_now
                .cmp(&a.usable_now)
                .then_with(|| b.max_dmg.cmp(&a.max_dmg))
        });
        threats.truncate(4);
        threats
    }

    #[allow(clippy::too_many_arguments)]
    fn build_hud_badges(
        state: &BattleState,
        evals: &[SkillEvaluation],
        speed_comparison: &str,
        inferred_sets: &[InferredSet],
        switch_recs: &[SwitchCandidate],
        tactical_notes: &[String],
        kill_line: Option<&KillLineInfo>,
        sim_advice: Option<&SimAdvice>,
        self_disadvantaged: bool,
        summary: &str,
        rois: &RoiConfig,
    ) -> Vec<HudBadge> {
        if state.scene == BattleScene::Overworld {
            return Vec::new();
        }
        if state.scene == BattleScene::LeadSelection {
            let team_str = if state.auto_team_slots.is_empty() {
                if state.auto_team_pets.is_empty() {
                    "正在扫描我方首发阵容...".to_string()
                } else {
                    format!("已识别本局阵容: {}", state.auto_team_pets.join(" / "))
                }
            } else {
                let parts: Vec<String> = state
                    .auto_team_slots
                    .iter()
                    .map(|s| match s.hp_max {
                        Some(hp) => format!("{}({hp})", s.pet_name),
                        None => s.pet_name.clone(),
                    })
                    .collect();
                format!("已识别本局阵容: {}", parts.join(" / "))
            };
            return vec![HudBadge {
                id: "summary".to_string(),
                x: 0.50,
                y: 0.11,
                kind: "summary".to_string(),
                rank: None,
                title: "选首发阶段 · 自动识队".to_string(),
                detail: team_str,
                accent: "best".to_string(),
            }];
        }

        let mut badges = Vec::new();
        let summary_title = match sim_advice {
            Some(sim) => format!("Expectimax · 实时胜率 {:.1}%", sim.winrate_pct),
            None => "Expectimax 战术建议".to_string(),
        };
        let sim_top = sim_advice
            .and_then(|s| s.top_actions.first())
            .map(|a| format!("MCTS首推:{}({:.0}%) · ", a.label, a.visit_pct))
            .unwrap_or_default();
        let cd_tag = if state.enemy_defense_on_cd {
            "[敌方防御CD] "
        } else {
            ""
        };
        let summary_detail = format!("{cd_tag}{sim_top}{summary}");
        badges.push(HudBadge {
            id: "summary".to_string(),
            x: 0.50,
            y: 0.035,
            kind: "summary".to_string(),
            rank: None,
            title: summary_title,
            detail: summary_detail,
            accent: "best".to_string(),
        });

        let unrevealed = inferred_sets
            .first()
            .map(|s| {
                if s.unrevealed_skills.is_empty() {
                    "技能已全暴露".to_string()
                } else {
                    format!(
                        "{}({:.0}%): 未露 {}",
                        s.set_name,
                        s.probability * 100.0,
                        s.unrevealed_skills.join("/")
                    )
                }
            })
            .unwrap_or_else(|| "暂无主流配置库匹配".to_string());

        let kill_tag = kill_line
            .map(|k| {
                format!(
                    "斩杀线 物≥{} / 魔≥{}",
                    k.enemy_phys_power_needed, k.enemy_magic_power_needed
                )
            })
            .unwrap_or_default();

        let enemy_detail = if !kill_tag.is_empty() {
            if let Some(first_note) = tactical_notes.first() {
                format!("{kill_tag} · {unrevealed} · {first_note}")
            } else {
                format!("{kill_tag} · {unrevealed}")
            }
        } else if let Some(first_note) = tactical_notes.first() {
            format!("{unrevealed} · {first_note}")
        } else {
            unrevealed
        };

        badges.push(HudBadge {
            id: "enemy_intel".to_string(),
            x: 0.76,
            y: 0.135,
            kind: "enemy".to_string(),
            rank: None,
            title: speed_comparison.to_string(),
            detail: enemy_detail,
            accent: if state.enemy_defense_on_cd {
                "best".to_string()
            } else {
                "neutral".to_string()
            },
        });

        if matches!(
            state.scene,
            BattleScene::BattleAnimation | BattleScene::EnemyFainted
        ) {
            if let Some(ev) = state.banner_events.first() {
                badges.push(HudBadge {
                    id: "banner_event".to_string(),
                    x: 0.50,
                    y: 0.115,
                    kind: "summary".to_string(),
                    rank: None,
                    title: "自动记牌捕捉".to_string(),
                    detail: ev.raw_text.clone(),
                    accent: "best".to_string(),
                });
            }
            return badges;
        }

        if let Some(top_sw) = switch_recs.first().filter(|s| {
            matches!(state.scene, BattleScene::ForcedSwitch | BattleScene::SwitchMenu)
                || s.score >= 70.0
                || self_disadvantaged
        }) {
            badges.push(HudBadge {
                id: "switch_rec".to_string(),
                x: 0.78,
                y: 0.86,
                kind: "switch".to_string(),
                rank: None,
                title: format!("换宠联防: {}", top_sw.pet_name),
                detail: top_sw.reason.clone(),
                accent: if state.scene == BattleScene::ForcedSwitch || self_disadvantaged {
                    "ko"
                } else {
                    "best"
                }
                .to_string(),
            });
        }

        if matches!(
            state.scene,
            BattleScene::ForcedSwitch | BattleScene::SwitchMenu
        ) {
            return badges;
        }

        for (idx, ev) in evals.iter().enumerate() {
            let rank = idx + 1;
            let Some(sk_roi) = rois.skills.iter().find(|r| r.slot == ev.slot) else {
                continue;
            };
            let x = (sk_roi.name.box_coords[2] + 0.015).min(0.45);
            let y = (sk_roi.name.box_coords[1] + sk_roi.name.box_coords[3]) * 0.5;

            let (title, accent) = if !ev.affordable {
                (format!("#{rank} 缺能"), "warn".to_string())
            } else if let Some(d) = &ev.damage {
                if d.is_ko_guaranteed {
                    (format!("#{rank} 必杀! {}x", d.type_mult), "ko".to_string())
                } else if d.is_ko_possible {
                    (
                        format!("#{rank} 斩杀线 {}~{}%", d.min_pct, d.max_pct),
                        "ko".to_string(),
                    )
                } else {
                    let tag = if rank == 1 { "推荐 " } else { "" };
                    (
                        format!("#{rank} {tag}{}~{}% ({}x)", d.min_pct, d.max_pct, d.type_mult),
                        if rank == 1 { "best" } else { "neutral" }.to_string(),
                    )
                }
            } else {
                let tag = if rank == 1 { "首推" } else { &ev.category };
                (
                    format!("#{rank} {tag}"),
                    if rank == 1 { "best" } else { "neutral" }.to_string(),
                )
            };

            badges.push(HudBadge {
                id: format!("skill_{}", ev.slot),
                x,
                y,
                kind: "skill".to_string(),
                rank: Some(rank),
                title,
                detail: ev.reason.clone(),
                accent,
            });
        }

        badges
    }
}

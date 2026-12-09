use crate::damage::{calculate_damage, estimate_speed_range, estimate_stats};
use crate::knowledge::KnowledgeBase;
use crate::models::{
    BattleAdvice, BattleState, EnemyThreat, HudBadge, InferredSet, PetData, RoiConfig, SkillData,
    SkillEvaluation, SkillSlotState,
};
use std::collections::HashMap;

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

        let mut self_nat = HashMap::new();
        self_nat.insert("spd", 1.1);
        let mut self_iv = HashMap::new();
        self_iv.insert("hp", 10);
        self_iv.insert("matk", 10);
        self_iv.insert("spd", 10);
        let self_stats = estimate_stats(
            &self_pet,
            level,
            Some(&self_nat),
            Some(&self_iv),
            state.self_unit.hp_max,
        );

        let mut enemy_iv = HashMap::new();
        enemy_iv.insert("hp", 10);
        enemy_iv.insert("atk", 10);
        enemy_iv.insert("matk", 10);
        enemy_iv.insert("spd", 10);
        let enemy_stats = estimate_stats(&enemy_pet, enemy_level, None, Some(&enemy_iv), None);

        let self_hp_cur = state.self_unit.hp_current.unwrap_or(self_stats["hp"]);
        let enemy_hp_pct = state.enemy_unit.hp_percent.unwrap_or(100.0);
        let enemy_hp_cur = (enemy_stats["hp"] as f64 * (enemy_hp_pct / 100.0)).round() as i32;

        let enemy_spd_range = estimate_speed_range(&enemy_pet, enemy_level);
        let self_spd = self_stats["spd"];
        let speed_comparison = if self_spd > enemy_spd_range.1 {
            format!(
                "我方明显先手（预估 {self_spd} vs 敌方 {}~{}）",
                enemy_spd_range.0, enemy_spd_range.1
            )
        } else if self_spd < enemy_spd_range.0 {
            format!(
                "我方后手劣势（预估 {self_spd} vs 敌方 {}~{}）",
                enemy_spd_range.0, enemy_spd_range.1
            )
        } else {
            format!(
                "同速/性格博弈区（预估 {self_spd} vs 敌方 {}~{}）",
                enemy_spd_range.0, enemy_spd_range.1
            )
        };

        let mut matchup_notes = Vec::new();
        for t in &self_pet.types {
            let m = kb.type_multiplier(t, &enemy_pet.types);
            if m >= 2.0 {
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
        let threat_ko_risk = enemy_top_threats.iter().any(|t| t.is_ko_possible);
        let speed_tied_or_slower = self_spd <= enemy_spd_range.1;

        let mut evals: Vec<SkillEvaluation> = state
            .self_skills
            .iter()
            .map(|slot| {
                Self::evaluate_skill(
                    kb,
                    slot,
                    &self_pet,
                    &enemy_pet,
                    &self_stats,
                    &enemy_stats,
                    self_hp_cur,
                    enemy_hp_cur,
                    enemy_hp_pct,
                    self_energy,
                    speed_tied_or_slower,
                    threat_ko_risk,
                )
            })
            .collect();

        evals.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let summary = if let Some(best) = evals.first().filter(|e| e.affordable) {
            format!("首推 [{}] {}（耗能 {}）：{}", best.slot, best.name, best.cost, best.reason)
        } else {
            "当前能量不足或技能未完整识别，建议聚能或观察敌方动作。".to_string()
        };

        let hud_badges = Self::build_hud_badges(
            &evals,
            &speed_comparison,
            &inferred_sets,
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
            summary,
        };

        (advice, hud_badges)
    }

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
    fn evaluate_skill(
        kb: &KnowledgeBase,
        slot_state: &SkillSlotState,
        self_pet: &PetData,
        enemy_pet: &PetData,
        self_stats: &HashMap<String, i32>,
        enemy_stats: &HashMap<String, i32>,
        self_hp_cur: i32,
        enemy_hp_cur: i32,
        enemy_hp_pct: f64,
        self_energy: i32,
        speed_tied_or_slower: bool,
        threat_ko_risk: bool,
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
                type_mult: None,
                damage: None,
                reason: format!("能量不足（需要 {cost}，当前 {self_energy}）"),
            };
        }

        if let Some(dmg) = calculate_damage(
            self_pet,
            enemy_pet,
            &sk,
            live_power,
            60,
            kb,
            self_stats,
            enemy_stats,
            Some(enemy_hp_cur),
        ) {
            let mut score = dmg.max_pct * 1.1 - cost as f64 * 4.0;
            let reason = if dmg.is_ko_guaranteed {
                score += 120.0;
                format!(
                    "稳定斩杀！预估 {}~{}（{}~{}%），倍率 {}x",
                    dmg.min_dmg, dmg.max_dmg, dmg.min_pct, dmg.max_pct, dmg.type_mult
                )
            } else if dmg.is_ko_possible {
                score += 65.0;
                format!(
                    "有机会高伤斩杀，预估 {}~{}（{}~{}%）",
                    dmg.min_dmg, dmg.max_dmg, dmg.min_pct, dmg.max_pct
                )
            } else {
                let eff_bonus = if cost <= 1 && live_power.unwrap_or(0) >= 90 {
                    15.0
                } else {
                    0.0
                };
                score += eff_bonus;
                let boost = if eff_bonus > 0.0 {
                    "，吃满低费/连击加成"
                } else {
                    ""
                };
                format!(
                    "预估伤害 {}~{}（{}~{}%，{}x）{boost}",
                    dmg.min_dmg, dmg.max_dmg, dmg.min_pct, dmg.max_pct, dmg.type_mult
                )
            };

            return SkillEvaluation {
                slot: slot_state.slot,
                name: sk.name,
                skill_type: sk.skill_type,
                category: sk.category,
                cost,
                live_power,
                affordable: true,
                score: (score * 10.0).round() / 10.0,
                type_mult: Some(dmg.type_mult),
                damage: Some(dmg),
                reason,
            };
        }

        let hp_ratio = self_hp_cur as f64 / self_stats["hp"].max(1) as f64;
        let (score, reason) = if sk.category == "防御" || sk.tags.iter().any(|t| t == "defense") {
            let s = 38.0
                + if threat_ko_risk || hp_ratio < 0.45 {
                    35.0
                } else {
                    10.0
                }
                - cost as f64 * 2.0;
            let r = if threat_ko_risk || hp_ratio < 0.45 {
                "先手防御拖回合/防敌方爆发".to_string()
            } else {
                "可用于防抓先手或试探对手高费爆发".to_string()
            };
            (s, r)
        } else if sk.tags.iter().any(|t| t == "speed_boost") {
            let s = if speed_tied_or_slower { 62.0 } else { 32.0 }
                + if enemy_hp_pct >= 70.0 { 8.0 } else { 0.0 }
                - cost as f64 * 2.0;
            let r = if speed_tied_or_slower {
                "抢先手权/同速局提速压制，应对防御还可额外提速".to_string()
            } else {
                "我方已具备速度优势，提速优先级次于直接输出".to_string()
            };
            (s, r)
        } else if sk.tags.iter().any(|t| t == "combo_setup") {
            let ok = hp_ratio >= 0.7 && enemy_hp_pct >= 65.0 && self_energy >= 4;
            let s = if ok { 58.0 } else { 30.0 } - cost as f64 * 2.0;
            let r = if hp_ratio >= 0.7 {
                "我方血量与能量充裕，叠连击提升后续低费爆发".to_string()
            } else {
                "残局或低血量下强化风险较高".to_string()
            };
            (s, r)
        } else {
            let r = if sk.effect_summary.is_empty() {
                "功能性状态技能".to_string()
            } else {
                sk.effect_summary.clone()
            };
            (35.0 - cost as f64 * 2.0, r)
        };

        SkillEvaluation {
            slot: slot_state.slot,
            name: sk.name,
            skill_type: sk.skill_type,
            category: sk.category,
            cost,
            live_power,
            affordable: true,
            score: (score * 10.0).round() / 10.0,
            type_mult: None,
            damage: None,
            reason,
        }
    }

    fn build_hud_badges(
        evals: &[SkillEvaluation],
        speed_comparison: &str,
        inferred_sets: &[InferredSet],
        summary: &str,
        rois: &RoiConfig,
    ) -> Vec<HudBadge> {
        let mut badges = Vec::new();
        badges.push(HudBadge {
            id: "summary".to_string(),
            x: 0.50,
            y: 0.035,
            kind: "summary".to_string(),
            rank: None,
            title: "战术建议".to_string(),
            detail: summary.to_string(),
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

        badges.push(HudBadge {
            id: "enemy_intel".to_string(),
            x: 0.76,
            y: 0.135,
            kind: "enemy".to_string(),
            rank: None,
            title: speed_comparison.to_string(),
            detail: unrevealed,
            accent: "neutral".to_string(),
        });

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

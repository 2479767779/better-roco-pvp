use crate::knowledge::KnowledgeBase;
use crate::models::{DamageEstimate, PetData, SkillData};
use std::collections::HashMap;

const STAT_GROWTH_HP_OFFSET: i32 = 110;
const STAT_GROWTH_OTHER_OFFSET: i32 = 42;

pub fn nature_multipliers(nature: &str) -> HashMap<&'static str, f64> {
    let mut m = HashMap::new();
    let key = nature.trim();
    if key.starts_with("胆小") {
        m.insert("spd", 1.1);
        m.insert("atk", 0.9);
    } else if key.starts_with("保守") {
        m.insert("matk", 1.1);
        m.insert("atk", 0.9);
    } else if key.starts_with("爽朗") {
        m.insert("spd", 1.1);
        m.insert("matk", 0.9);
    } else if key.starts_with("固执") {
        m.insert("atk", 1.1);
        m.insert("matk", 0.9);
    } else if key.starts_with("大胆") {
        m.insert("def", 1.1);
        m.insert("atk", 0.9);
    } else if key.starts_with("淘气") {
        m.insert("def", 1.1);
        m.insert("matk", 0.9);
    } else if key.starts_with("温和") || key.starts_with("沉着") {
        m.insert("mdef", 1.1);
        m.insert("atk", 0.9);
    } else if key.starts_with("慎重") {
        m.insert("mdef", 1.1);
        m.insert("matk", 0.9);
    } else if key.starts_with("急躁") {
        m.insert("spd", 1.1);
        m.insert("def", 0.9);
    } else if key.starts_with("天真") {
        m.insert("spd", 1.1);
        m.insert("mdef", 0.9);
    }
    m
}

pub fn ivs_from_list(selected_stats: &[String]) -> HashMap<&'static str, i32> {
    let mut map = HashMap::new();
    for k in ["hp", "atk", "matk", "def", "mdef", "spd"] {
        map.insert(k, 0);
    }
    for s in selected_stats.iter().take(3) {
        match s.as_str() {
            "hp" => { map.insert("hp", 10); }
            "atk" => { map.insert("atk", 10); }
            "matk" => { map.insert("matk", 10); }
            "def" => { map.insert("def", 10); }
            "mdef" => { map.insert("mdef", 10); }
            "spd" => { map.insert("spd", 10); }
            _ => {}
        }
    }
    map
}

pub fn estimate_stats(
    pet: &PetData,
    level: i32,
    nature_mod: Option<&HashMap<&str, f64>>,
    ivs: Option<&HashMap<&str, i32>>,
    hp_max_override: Option<i32>,
) -> HashMap<String, i32> {
    let base_hp = pet.base_stats.get("hp").copied().unwrap_or(100);
    let hp_iv = ivs.and_then(|m| m.get("hp").copied()).unwrap_or(10);
    let mut hp = ((2 * base_hp + hp_iv + 60) * level) / 100 + level + STAT_GROWTH_HP_OFFSET;
    if let Some(ov) = hp_max_override {
        if ov > 0 {
            hp = ov;
        }
    }

    let mut stats = HashMap::new();
    stats.insert("hp".to_string(), hp);

    for key in ["atk", "matk", "def", "mdef", "spd"] {
        let base_v = pet.base_stats.get(key).copied().unwrap_or(80);
        let default_iv = if matches!(key, "spd" | "matk" | "atk") { 10 } else { 0 };
        let iv = ivs.and_then(|m| m.get(key).copied()).unwrap_or(default_iv);
        let raw = ((2 * base_v + iv + 35) * level) / 100 + STAT_GROWTH_OTHER_OFFSET;
        let mult = nature_mod.and_then(|m| m.get(key).copied()).unwrap_or(1.0);
        stats.insert(key.to_string(), (raw as f64 * mult).round() as i32);
    }
    stats
}

pub fn estimate_speed_range(pet: &PetData, level: i32) -> (i32, i32) {
    let mut low_nat = HashMap::new();
    low_nat.insert("spd", 0.9);
    let mut low_iv = HashMap::new();
    low_iv.insert("spd", 0);
    let low = estimate_stats(pet, level, Some(&low_nat), Some(&low_iv), None)["spd"];

    let mut high_nat = HashMap::new();
    high_nat.insert("spd", 1.1);
    let mut high_iv = HashMap::new();
    high_iv.insert("spd", 10);
    let high = estimate_stats(pet, level, Some(&high_nat), Some(&high_iv), None)["spd"];

    (low, high)
}

/// Starfall mark execute formula (from community PVP mechanics: x^2 + 24x - 24).
pub fn starfall_execute_damage(stacks: u32) -> u32 {
    if stacks == 0 {
        0
    } else {
        stacks * stacks + 24 * stacks - 24
    }
}

pub fn calculate_damage(
    attacker: &PetData,
    defender: &PetData,
    skill: &SkillData,
    live_power: Option<i32>,
    level: i32,
    kb: &KnowledgeBase,
    attacker_stats: &HashMap<String, i32>,
    defender_stats: &HashMap<String, i32>,
    defender_hp_current: Option<i32>,
) -> Option<DamageEstimate> {
    let effective_power = live_power.or(skill.power)?;
    if effective_power <= 0 || !matches!(skill.category.as_str(), "物理" | "魔法") {
        return None;
    }

    let (atk_val, def_val) = if skill.category == "物理" {
        (
            attacker_stats.get("atk").copied().unwrap_or(150) as f64,
            defender_stats.get("def").copied().unwrap_or(120).max(1) as f64,
        )
    } else {
        (
            attacker_stats.get("matk").copied().unwrap_or(150) as f64,
            defender_stats.get("mdef").copied().unwrap_or(120).max(1) as f64,
        )
    };

    let stab = if attacker.types.iter().any(|t| t == &skill.skill_type) {
        1.25
    } else {
        1.0
    };
    let type_mult = kb.type_multiplier(&skill.skill_type, &defender.types);

    let base_dmg = (((2.0 * level as f64 / 5.0 + 2.0)
        * effective_power as f64
        * (atk_val / def_val))
        / 50.0)
        + 2.0;
    let modified = base_dmg * stab * type_mult * skill.hits.max(1) as f64;

    let min_dmg = (modified * 0.85).floor().max(1.0) as i32;
    let max_dmg = (modified * 1.00).floor().max(1.0) as i32;

    let target_max_hp = defender_stats.get("hp").copied().unwrap_or(360).max(1);
    let target_cur_hp = defender_hp_current.unwrap_or(target_max_hp);

    Some(DamageEstimate {
        min_dmg,
        max_dmg,
        min_pct: ((min_dmg as f64 / target_max_hp as f64) * 1000.0).round() / 10.0,
        max_pct: ((max_dmg as f64 / target_max_hp as f64) * 1000.0).round() / 10.0,
        type_mult,
        stab,
        effective_power,
        is_ko_guaranteed: min_dmg >= target_cur_hp,
        is_ko_possible: max_dmg >= target_cur_hp,
    })
}

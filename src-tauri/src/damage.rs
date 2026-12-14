use crate::knowledge::KnowledgeBase;
use crate::models::{DamageEstimate, PetData, SkillData};
use std::collections::HashMap;

const PVP_STAR_RATING: i32 = 5;
const PVP_GROWTH_LEVEL: i32 = 50;

/// Returns additive nature modifiers (`+0.2` boost / `-0.1` penalty at 5★ PVP rules)
/// covering all 25 standard Roco Kingdom natures.
pub fn nature_deltas(nature: &str) -> HashMap<&'static str, f64> {
    let mut m = HashMap::new();
    let key = nature.trim();

    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| key.starts_with(p));

    if starts(&["孤僻"]) {
        m.insert("atk", 0.2);
        m.insert("def", -0.1);
    } else if starts(&["固执"]) {
        m.insert("atk", 0.2);
        m.insert("matk", -0.1);
    } else if starts(&["调皮"]) {
        m.insert("atk", 0.2);
        m.insert("mdef", -0.1);
    } else if starts(&["勇敢"]) {
        m.insert("atk", 0.2);
        m.insert("spd", -0.1);
    } else if starts(&["大胆"]) {
        m.insert("def", 0.2);
        m.insert("atk", -0.1);
    } else if starts(&["淘气"]) {
        m.insert("def", 0.2);
        m.insert("matk", -0.1);
    } else if starts(&["无虑"]) {
        m.insert("def", 0.2);
        m.insert("mdef", -0.1);
    } else if starts(&["悠闲"]) {
        m.insert("def", 0.2);
        m.insert("spd", -0.1);
    } else if starts(&["保守"]) {
        m.insert("matk", 0.2);
        m.insert("atk", -0.1);
    } else if starts(&["稳重"]) {
        m.insert("matk", 0.2);
        m.insert("def", -0.1);
    } else if starts(&["马虎"]) {
        m.insert("matk", 0.2);
        m.insert("mdef", -0.1);
    } else if starts(&["冷静"]) {
        m.insert("matk", 0.2);
        m.insert("spd", -0.1);
    } else if starts(&["沉着", "温和"]) {
        m.insert("mdef", 0.2);
        m.insert("atk", -0.1);
    } else if starts(&["温顺"]) {
        m.insert("mdef", 0.2);
        m.insert("def", -0.1);
    } else if starts(&["慎重"]) {
        m.insert("mdef", 0.2);
        m.insert("matk", -0.1);
    } else if starts(&["狂妄", "自大"]) {
        m.insert("mdef", 0.2);
        m.insert("spd", -0.1);
    } else if starts(&["胆小"]) {
        m.insert("spd", 0.2);
        m.insert("atk", -0.1);
    } else if starts(&["急躁"]) {
        m.insert("spd", 0.2);
        m.insert("def", -0.1);
    } else if starts(&["爽朗", "开朗"]) {
        m.insert("spd", 0.2);
        m.insert("matk", -0.1);
    } else if starts(&["天真"]) {
        m.insert("spd", 0.2);
        m.insert("mdef", -0.1);
    }
    m
}

/// Returns multiplicative nature factors (`1.2` / `0.9` / `1.0`) for stat calculation.
pub fn nature_multipliers(nature: &str) -> HashMap<&'static str, f64> {
    nature_deltas(nature)
        .into_iter()
        .map(|(k, delta)| (k, 1.0 + delta))
        .collect()
}

pub fn ivs_from_list(selected_stats: &[String]) -> HashMap<&'static str, i32> {
    let mut map = HashMap::new();
    for k in ["hp", "atk", "matk", "def", "mdef", "spd"] {
        map.insert(k, 0);
    }
    for s in selected_stats.iter().take(3) {
        match s.as_str() {
            "hp" => {
                map.insert("hp", 10);
            }
            "atk" => {
                map.insert("atk", 10);
            }
            "matk" => {
                map.insert("matk", 10);
            }
            "def" => {
                map.insert("def", 10);
            }
            "mdef" => {
                map.insert("mdef", 10);
            }
            "spd" => {
                map.insert("spd", 10);
            }
            _ => {}
        }
    }
    map
}

#[inline]
fn round_to_int(x: f32) -> i32 {
    (x + 0.5).floor() as i32
}

/// Computes Lv60 5★ PVP combat panel stats using the verified Formula v3 stat chain.
pub fn estimate_stats(
    pet: &PetData,
    level: i32,
    nature_mod: Option<&HashMap<&str, f64>>,
    ivs: Option<&HashMap<&str, i32>>,
    hp_max_override: Option<i32>,
) -> HashMap<String, i32> {
    let base_hp = pet.base_stats.get("hp").copied().unwrap_or(100);
    let hp_iv_raw = ivs.and_then(|m| m.get("hp").copied()).unwrap_or(10);
    let hp_iv_scaled = hp_iv_raw * (PVP_STAR_RATING + 1);
    let hp_core = (2 * base_hp + hp_iv_scaled) as f32;
    let hp_nat = nature_mod.and_then(|m| m.get("hp").copied()).unwrap_or(1.0) as f32;
    let hp_inner = round_to_int((hp_core / 100.0) * (level + 25) as f32 + (level + 10) as f32) as f32;
    let mut hp = round_to_int(hp_inner * hp_nat) + 2 * PVP_GROWTH_LEVEL;
    if let Some(ov) = hp_max_override {
        if ov > 0 {
            hp = ov;
        }
    }

    let mut stats = HashMap::new();
    stats.insert("hp".to_string(), hp);

    for key in ["atk", "matk", "def", "mdef", "spd"] {
        let base_v = pet.base_stats.get(key).copied().unwrap_or(80);
        let default_iv = if matches!(key, "spd" | "matk" | "atk") {
            10
        } else {
            0
        };
        let iv_raw = ivs.and_then(|m| m.get(key).copied()).unwrap_or(default_iv);
        let iv_scaled = iv_raw * (PVP_STAR_RATING + 1);
        let core = (2 * base_v + iv_scaled) as f32;
        let mult = nature_mod.and_then(|m| m.get(key).copied()).unwrap_or(1.0) as f32;
        let inner = round_to_int((core / 200.0) * (level + 50) as f32 + 10.0) as f32;
        let val = round_to_int(inner * mult) + PVP_GROWTH_LEVEL;
        stats.insert(key.to_string(), val);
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
    high_nat.insert("spd", 1.2);
    let mut high_iv = HashMap::new();
    high_iv.insert("spd", 10);
    let high = estimate_stats(pet, level, Some(&high_nat), Some(&high_iv), None)["spd"];

    (low, high)
}

/// Returns true if nature string indicates an unknown / random-team build.
pub fn is_random_nature(nature: &str) -> bool {
    let key = nature.trim();
    key.starts_with("未知") || key.starts_with("随机")
}

/// Infers whether a pet has 10 HP IV from its observed Lv60 5★ max HP.
pub fn infer_hp_iv_from_max_hp(pet: &PetData, observed_hp_max: i32, level: i32) -> bool {
    let mut iv0 = HashMap::new();
    iv0.insert("hp", 0);
    let hp_iv0 = estimate_stats(pet, level, None, Some(&iv0), None)["hp"];

    let mut iv10 = HashMap::new();
    iv10.insert("hp", 10);
    let hp_iv10 = estimate_stats(pet, level, None, Some(&iv10), None)["hp"];

    observed_hp_max >= (hp_iv0 + hp_iv10 + 1) / 2
}

/// Formula v3 reverse kill-line: minimum Display Power required to OHKO `target_hp`.
pub fn reverse_kill_display_power(target_hp: i32, atk_stat: i32, def_stat: i32, level: i32) -> i32 {
    let level_coeff = (level as f64 * 0.45 + 10.0) / 41.0;
    ((target_hp.max(1) as f64 * def_stat.max(1) as f64)
        / (atk_stat.max(1) as f64 * level_coeff.max(0.01)))
    .ceil() as i32
}

/// Formula v3 stat stage multiplier: `(1 + atk_up + def_down) / (1 + atk_down + def_up)`.
pub fn stage_multiplier(atk_up: f64, atk_down: f64, def_up: f64, def_down: f64) -> f64 {
    (1.0 + atk_up.max(0.0) + def_down.max(0.0))
        / (1.0 + atk_down.max(0.0) + def_up.max(0.0)).max(0.1)
}

/// Starfall mark execute formula (from community PVP mechanics: x^2 + 24x - 24).
pub fn starfall_execute_damage(stacks: u32) -> u32 {
    if stacks == 0 {
        0
    } else {
        stacks * stacks + 24 * stacks - 24
    }
}

/// Freeze lethal threshold: pet faints strictly when `current_hp < floor(max_hp * 0.05 * stacks)`.
pub fn freeze_lethal_threshold(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.05 * stacks as f64).floor() as i32
    }
}

/// End-of-turn Poison damage: `floor(max_hp * 0.03 * stacks * type_mult)`.
pub fn poison_tick_damage(max_hp: i32, stacks: u32, type_mult: f64) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.03 * stacks as f64 * type_mult).floor() as i32
    }
}

/// End-of-turn Burn damage: `floor(max_hp * 0.02 * stacks * type_mult)` (stacks halve afterward).
pub fn burn_tick_damage(max_hp: i32, stacks: u32, type_mult: f64) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.02 * stacks as f64 * type_mult).floor() as i32
    }
}

/// End-of-turn Leech/Parasite drain damage: `floor(max_hp * 0.02 * stacks)`.
pub fn leech_tick_damage(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.02 * stacks as f64).floor() as i32
    }
}

/// Formula v3 damage estimation.
/// When `live_power` is `Some(_)`, the in-game skill card already includes 1.25x STAB and trait boosts,
/// so `stab` is set to `1.0` to avoid double counting.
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

    let stab = if live_power.is_some() {
        1.0
    } else if attacker.types.iter().any(|t| t == &skill.skill_type) {
        1.25
    } else {
        1.0
    };
    let type_mult = kb.type_multiplier(&skill.skill_type, &defender.types);

    // Formula v3: level_coeff = (level * 45 / 100 + 10) / 41 (Lv60 -> 37/41)
    let level_coeff = (level as f64 * 0.45 + 10.0) / 41.0;
    let display_power = effective_power as f64 * stab * type_mult;
    let raw_dmg = (atk_val * display_power * level_coeff / def_val) * skill.hits.max(1) as f64;

    let min_dmg = (raw_dmg * 0.92).floor().max(1.0) as i32;
    let max_dmg = ((raw_dmg * 1.08).floor().max(1.0) as i32).max(min_dmg);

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

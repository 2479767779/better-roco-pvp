use crate::effects::Weather;
use std::collections::HashMap;

pub const PVP_LEVEL: i32 = 60;
pub const PVP_STAR_RATING: i32 = 5;
pub const PVP_GROWTH_LEVEL: i32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResistRule {
    /// 0.5^r (matching existing KnowledgeBase::type_multiplier)
    Multiplicative,
    /// 1.0 / (1.0 + r) (matching roco-claude 1/3x for double resist)
    Harmonic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BaseStats {
    pub hp: i32,
    pub atk: i32,
    pub matk: i32,
    pub def: i32,
    pub mdef: i32,
    pub spd: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CombatStats {
    pub hp: i32,
    pub atk: i32,
    pub matk: i32,
    pub def: i32,
    pub mdef: i32,
    pub spd: i32,
}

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

pub fn nature_multipliers(nature: &str) -> HashMap<&'static str, f64> {
    nature_deltas(nature)
        .into_iter()
        .map(|(k, delta)| (k, 1.0 + delta))
        .collect()
}

/// Returns [hp, atk, matk, def, mdef, spd] IV values (up to 3 stats at 10).
pub fn ivs_from_list(selected_stats: &[String]) -> [i32; 6] {
    let mut out = [0i32; 6];
    for s in selected_stats.iter().take(3) {
        match s.as_str() {
            "hp" => out[0] = 10,
            "atk" => out[1] = 10,
            "matk" => out[2] = 10,
            "def" => out[3] = 10,
            "mdef" => out[4] = 10,
            "spd" => out[5] = 10,
            _ => {}
        }
    }
    out
}

#[inline]
fn round_to_int(x: f32) -> i32 {
    (x + 0.5).floor() as i32
}

/// Computes Lv60 5★ PVP combat panel stats using Formula v3.
pub fn compute_stats(
    base: &BaseStats,
    level: i32,
    nature: &str,
    ivs_list: &[String],
) -> CombatStats {
    let nat = nature_multipliers(nature);
    let ivs = ivs_from_list(ivs_list);

    let hp_iv_scaled = ivs[0] * (PVP_STAR_RATING + 1);
    let hp_core = (2 * base.hp + hp_iv_scaled) as f32;
    let hp_nat = nat.get("hp").copied().unwrap_or(1.0) as f32;
    let hp_inner =
        round_to_int((hp_core / 100.0) * (level + 25) as f32 + (level + 10) as f32) as f32;
    let hp = round_to_int(hp_inner * hp_nat) + 2 * PVP_GROWTH_LEVEL;

    let calc_other = |base_v: i32, iv_raw: i32, key: &str| -> i32 {
        let iv_scaled = iv_raw * (PVP_STAR_RATING + 1);
        let core = (2 * base_v + iv_scaled) as f32;
        let mult = nat.get(key).copied().unwrap_or(1.0) as f32;
        let inner = round_to_int((core / 200.0) * (level + 50) as f32 + 10.0) as f32;
        round_to_int(inner * mult) + PVP_GROWTH_LEVEL
    };

    CombatStats {
        hp,
        atk: calc_other(base.atk, ivs[1], "atk"),
        matk: calc_other(base.matk, ivs[2], "matk"),
        def: calc_other(base.def, ivs[3], "def"),
        mdef: calc_other(base.mdef, ivs[4], "mdef"),
        spd: calc_other(base.spd, ivs[5], "spd"),
    }
}

pub fn type_multiplier(
    chart: &HashMap<String, HashMap<String, f64>>,
    atk_type: &str,
    def_types: &[String],
    resist_rule: ResistRule,
) -> f64 {
    if atk_type.is_empty() || def_types.is_empty() {
        return 1.0;
    }
    let Some(row) = chart.get(atk_type) else {
        return 1.0;
    };
    let mut weak_count: i32 = 0;
    let mut resist_count: i32 = 0;
    for dt in def_types {
        let v = row.get(dt).copied().unwrap_or(1.0);
        if v > 1.5 {
            weak_count += 1;
        } else if v < 0.75 {
            resist_count += 1;
        }
    }
    if weak_count > resist_count {
        1.0 + (weak_count - resist_count) as f64
    } else if resist_count > weak_count {
        let net = resist_count - weak_count;
        match resist_rule {
            ResistRule::Multiplicative => 0.5_f64.powi(net),
            ResistRule::Harmonic => 1.0 / (1.0 + net as f64),
        }
    } else {
        1.0
    }
}

#[inline]
pub fn stage_multiplier(atk_up: f64, atk_down: f64, def_up: f64, def_down: f64) -> f64 {
    (1.0 + atk_up.max(0.0) + def_down.max(0.0))
        / (1.0 + atk_down.max(0.0) + def_up.max(0.0)).max(0.1)
}

/// Stat difference ladder power (used by 闪击 / 鸣沙陷阱).
pub fn stat_diff_ladder_power(diff: i32) -> i32 {
    if diff < 0 {
        60
    } else if diff <= 14 {
        100
    } else {
        let steps = (diff - 15) / 15;
        (130 + steps * 10).min(200)
    }
}

#[inline]
pub fn starfall_execute_damage(stacks: u32) -> i32 {
    if stacks == 0 {
        0
    } else {
        (stacks * stacks + 24 * stacks - 24) as i32
    }
}

#[inline]
pub fn freeze_lethal_threshold(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.05 * stacks as f64).floor() as i32
    }
}

#[inline]
pub fn poison_tick_damage(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.03 * stacks as f64).floor() as i32
    }
}

#[inline]
pub fn burn_tick_damage(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.02 * stacks as f64).floor() as i32
    }
}

#[inline]
pub fn leech_tick_damage(max_hp: i32) -> i32 {
    if max_hp <= 0 {
        0
    } else {
        (max_hp as f64 * 0.06).floor() as i32
    }
}

#[inline]
pub fn thorns_entry_damage(max_hp: i32, stacks: u32) -> i32 {
    if max_hp <= 0 || stacks == 0 {
        0
    } else {
        (max_hp as f64 * 0.06 * stacks as f64).floor() as i32
    }
}

#[allow(clippy::too_many_arguments)]
pub fn calculate_hit_damage(
    atk_stat: f64,
    def_stat: f64,
    effective_power: i32,
    attacker_types: &[String],
    skill_type: &str,
    defender_types: &[String],
    chart: &HashMap<String, HashMap<String, f64>>,
    resist_rule: ResistRule,
    stage_mult: f64,
    weather: Weather,
    extra_power_mult: f64,
    defense_dr: f64,
    hits: i32,
    roll: f64,
    level: i32,
) -> i32 {
    if effective_power <= 0 || defense_dr >= 1.0 {
        return 0;
    }
    let stab = if attacker_types.iter().any(|t| t == skill_type) {
        1.25
    } else {
        1.0
    };
    let t_mult = type_multiplier(chart, skill_type, defender_types, resist_rule);
    let weather_mult = if weather == Weather::Rain && skill_type == "水" {
        1.5
    } else {
        1.0
    };
    let dr_factor = (1.0 - defense_dr).clamp(0.0, 1.0);
    let level_coeff = (level as f64 * 0.45 + 10.0) / 41.0;

    let display_power =
        effective_power as f64 * stab * t_mult * stage_mult * weather_mult * extra_power_mult;
    let raw = (atk_stat * display_power * dr_factor * level_coeff / def_stat.max(1.0))
        * hits.max(1) as f64
        * roll;
    (raw.floor() as i32).max(1)
}

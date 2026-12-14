use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub enum TraitEffect {
    LowCostPowerBoost { max_cost: i32, mult: f64 },
    TypePowerBoost { skill_type: String, mult: f64 },
    DamageTakenMult(f64),
    SuperEffectiveBoost { stat_pct: f64, energy_gain: i32 },
    EndTurnHealPct(f64),
    EndTurnEnergy(i32),
    OnEntrySpeedFlat(i32),
    StarfallBonusStacks(u32),
}

fn re_low_cost_boost() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"能耗\s*(\d+)\s*技能威力\s*\+\s*(\d+)%").unwrap())
}

fn re_dr_pct() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"减伤\s*(\d+)%").unwrap())
}

pub fn compile_traits(traits: &[String]) -> Vec<TraitEffect> {
    let mut out = Vec::new();
    for raw in traits {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }

        // Named curated traits
        if t.contains("国王威严") {
            out.push(TraitEffect::LowCostPowerBoost {
                max_cost: 1,
                mult: 1.5,
            });
            continue;
        }
        if t.contains("爆燃") || t.contains("助燃") {
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "火".to_string(),
                mult: 1.2,
            });
            continue;
        }
        if t.contains("激流") {
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "水".to_string(),
                mult: 1.2,
            });
            continue;
        }
        if t.contains("蓄电共鸣") {
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "电".to_string(),
                mult: 1.2,
            });
            continue;
        }
        if t.contains("暗夜猎手") {
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "恶".to_string(),
                mult: 1.15,
            });
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "冰".to_string(),
                mult: 1.15,
            });
            continue;
        }
        if t.contains("重锤冲击") {
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "武".to_string(),
                mult: 1.15,
            });
            out.push(TraitEffect::TypePowerBoost {
                skill_type: "机械".to_string(),
                mult: 1.15,
            });
            continue;
        }
        if t.contains("坚固甲壳") {
            out.push(TraitEffect::DamageTakenMult(0.85));
            continue;
        }
        if t.contains("湿润体质") {
            out.push(TraitEffect::DamageTakenMult(0.88));
            continue;
        }
        if t.contains("最好的伙伴") {
            out.push(TraitEffect::SuperEffectiveBoost {
                stat_pct: 0.20,
                energy_gain: 2,
            });
            continue;
        }
        if t.contains("光合吸收") {
            out.push(TraitEffect::EndTurnHealPct(0.05));
            continue;
        }
        if t.contains("芳香扩散") {
            out.push(TraitEffect::EndTurnEnergy(1));
            continue;
        }
        if t.contains("极速突进") || t.contains("先声夺人") {
            out.push(TraitEffect::OnEntrySpeedFlat(25));
            continue;
        }
        if t.contains("星陨秘术") {
            out.push(TraitEffect::StarfallBonusStacks(1));
            continue;
        }

        // Generic description fallback parsing
        if let Some(cap) = re_low_cost_boost().captures(t) {
            if let (Ok(mc), Ok(pct)) = (cap[1].parse::<i32>(), cap[2].parse::<f64>()) {
                out.push(TraitEffect::LowCostPowerBoost {
                    max_cost: mc,
                    mult: 1.0 + pct / 100.0,
                });
            }
        }
        if t.contains("造成克制伤害后") {
            let pct = if t.contains("20%") { 0.20 } else { 0.15 };
            let en = if t.contains("回复2能量") { 2 } else { 1 };
            out.push(TraitEffect::SuperEffectiveBoost {
                stat_pct: pct,
                energy_gain: en,
            });
        }
        if let Some(cap) = re_dr_pct().captures(t) {
            if let Ok(pct) = cap[1].parse::<f64>() {
                let factor = (1.0 - pct / 100.0).clamp(0.5, 0.98);
                out.push(TraitEffect::DamageTakenMult(factor));
            }
        }
        if t.contains("回复") && (t.contains("生命") || t.contains("HP")) {
            out.push(TraitEffect::EndTurnHealPct(0.05));
        }
    }
    out
}

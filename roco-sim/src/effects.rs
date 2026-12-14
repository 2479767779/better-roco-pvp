use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacroCategory {
    Attack,
    Defense,
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetSide {
    SelfSide,
    EnemySide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatKind {
    Atk,
    MAtk,
    Def,
    MDef,
    BothAtk,
    BothDef,
    AtkDef,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebuffKind {
    Freeze,
    Poison,
    Burn,
    Leech,
    Cute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PositiveMark {
    Photosynthesis,
    Wet,
    Attack,
    Charge,
    Wind,
    Dragon,
    Spark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NegativeMark {
    Slow,
    Thorns,
    SoulDrain,
    Starfall,
    PoisonMark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Blizzard,
    Sandstorm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatDiffKind {
    Speed,
    Defense,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EffectOp {
    StatPct {
        target: TargetSide,
        stat: StatKind,
        delta_pct: f64,
    },
    SpeedFlat {
        target: TargetSide,
        delta: i32,
    },
    HealPct {
        target: TargetSide,
        pct: f64,
    },
    GainEnergy {
        target: TargetSide,
        amount: i32,
    },
    StealEnergy {
        amount: i32,
    },
    TempCostPenalty {
        target: TargetSide,
        amount: i32,
    },
    AddCombo {
        amount: i32,
    },
    NextAtkPowerMult {
        mult: f64,
    },
    AddGlobalPowerBonus {
        amount: i32,
    },
    NextTurnPriority {
        amount: i32,
    },
    ApplyDebuff {
        target: TargetSide,
        debuff: DebuffKind,
        stacks: u32,
    },
    DoubleDebuff {
        target: TargetSide,
        debuff: DebuffKind,
    },
    ApplyPositiveMark {
        target: TargetSide,
        mark: PositiveMark,
        stacks: u32,
    },
    ApplyNegativeMark {
        target: TargetSide,
        mark: NegativeMark,
        stacks: u32,
    },
    DispelEnemyBuffs,
    DispelAllMarks {
        both_sides: bool,
        matk_per_stack: f64,
        burn_per_stack: u32,
    },
    ConvertEnemyMarksToBurn {
        mult: u32,
    },
    SetWeather {
        weather: Weather,
    },
    BanSwitch {
        target: TargetSide,
        turns: u8,
    },
    StunNextTurn {
        target: TargetSide,
    },
    ForceSwitchOut {
        target: TargetSide,
    },
}

#[derive(Debug, Clone)]
pub struct RawSkillRow {
    pub name: String,
    pub skill_type: String,
    pub category: String,
    pub cost: i32,
    pub power: Option<i32>,
    pub priority: i32,
    pub hits: i32,
    pub tags: Vec<String>,
    pub effect_summary: String,
}

#[derive(Debug, Clone)]
pub struct CompiledSkill {
    pub id: usize,
    pub name: String,
    pub skill_type: String,
    pub category: String,
    pub macro_cat: MacroCategory,
    pub cost: i32,
    pub power: Option<i32>,
    pub priority: i32,
    pub base_hits: i32,
    pub is_combo_skill: bool,
    pub is_swift: bool,
    pub damage_reduction: f64,
    pub counter_target: Option<MacroCategory>,
    pub counter_interrupt: bool,
    pub counter_reflect: bool,
    pub counter_power_mult: f64,
    pub counter_hits_mult: i32,
    pub counter_replaces_base: bool,
    pub stat_diff_scaling: Option<StatDiffKind>,
    pub switch_punish_power: i32,
    pub empty_energy_bonus: i32,
    pub low_enemy_energy_mult: Option<(i32, f64)>,
    pub endure_on_counter: bool,
    pub absorb_heal_on_counter: bool,
    pub permanent_power_inc: i32,
    pub permanent_cost_delta: i32,
    pub ignore_stat_mods_on_counter: bool,
    pub base_effects: Vec<EffectOp>,
    pub counter_effects: Vec<EffectOp>,
}

fn re_counter_split() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"应对(攻击|防御|状态)[：:]?(.*)").unwrap())
}
fn re_dr() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"减伤\s*(\d+)%").unwrap())
}
fn re_hits() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)\s*连击").unwrap())
}
fn re_combo_gain() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"连击数\s*\+\s*(\d+)").unwrap())
}
fn re_prio_plus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"先手\s*\+\s*(\d+)").unwrap())
}
fn re_prio_minus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"先手\s*-\s*(\d+)").unwrap())
}
fn re_power_mult() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"威力变为\s*(\d+(?:\.\d+)?)\s*倍").unwrap())
}
fn re_power_pct() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"威力\s*\+\s*(\d+)%").unwrap())
}
fn re_global_power() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"全技能威力\s*\+\s*(\d+)").unwrap())
}
fn re_perm_power() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"威力永久\s*\+\s*(\d+)").unwrap())
}
fn re_perm_cost_minus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"能耗永久\s*-\s*(\d+)").unwrap())
}
fn re_perm_cost_plus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"能耗永久\s*\+\s*(\d+)").unwrap())
}
fn re_heal_pct() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"回复\s*(\d+)%\s*生命").unwrap())
}
fn re_steal_en() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"偷取敌方\s*(\d+)\s*能量").unwrap())
}
fn re_gain_en() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"回复\s*(\d+)\s*能量").unwrap())
}
fn re_temp_cost() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"能耗\s*\+\s*(\d+)").unwrap())
}
fn re_spd_plus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"速度\s*\+\s*(\d+)").unwrap())
}
fn re_spd_minus() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"速度\s*-\s*(\d+)").unwrap())
}
fn re_stat_pct() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(提升|降低|获得)?(自身|自己|敌方)?(\d+)%?(物攻|魔攻|物防|魔防|双攻|双防|攻防)(?:[+-]|和|、)?(\d+)?%?").unwrap()
    })
}
fn re_stat_explicit_pct() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(物攻|魔攻|物防|魔防|双攻|双防|攻防|物攻和魔攻|物攻和物防)\s*([+-])\s*(\d+)%").unwrap()
    })
}
fn re_debuff_stacks() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)\s*层\s*(冻结|中毒|灼烧|萌化)").unwrap())
}
fn re_mark_stacks() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(\d+)\s*层\s*(光合印记|湿润印记|攻击印记|蓄势印记|风起印记|龙噬印记|蓄电印记|减速印记|棘刺印记|降灵印记|星陨印记|中毒印记)").unwrap()
    })
}
fn re_ban_switch() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)\s*回合无法换宠").unwrap())
}

fn target_from_clause(clause: &str, default_self: bool) -> TargetSide {
    if clause.contains("敌方") {
        TargetSide::EnemySide
    } else if clause.contains("自己") || clause.contains("自身") {
        TargetSide::SelfSide
    } else if default_self {
        TargetSide::SelfSide
    } else {
        TargetSide::EnemySide
    }
}

fn parse_clause_effects(clause: &str, macro_cat: MacroCategory) -> Vec<EffectOp> {
    let mut ops = Vec::new();
    if clause.trim().is_empty() {
        return ops;
    }

    // Energy
    if let Some(cap) = re_steal_en().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            ops.push(EffectOp::StealEnergy { amount: n });
        }
    } else if let Some(cap) = re_gain_en().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            let t = target_from_clause(clause, true);
            ops.push(EffectOp::GainEnergy {
                target: t,
                amount: n,
            });
        }
    }

    if clause.contains("全技能能耗+") || clause.contains("释放的技能能耗+") {
        if let Some(cap) = re_temp_cost().captures(clause) {
            if let Ok(n) = cap[1].parse::<i32>() {
                ops.push(EffectOp::TempCostPenalty {
                    target: TargetSide::EnemySide,
                    amount: n,
                });
            }
        }
    }

    // Heal
    if let Some(cap) = re_heal_pct().captures(clause) {
        if let Ok(p) = cap[1].parse::<f64>() {
            ops.push(EffectOp::HealPct {
                target: TargetSide::SelfSide,
                pct: p / 100.0,
            });
        }
    }

    // Combo
    if let Some(cap) = re_combo_gain().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            ops.push(EffectOp::AddCombo { amount: n });
        }
    }

    // Global power bonus
    if let Some(cap) = re_global_power().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            ops.push(EffectOp::AddGlobalPowerBonus { amount: n });
        }
    }

    // Speed flat
    if let Some(cap) = re_spd_plus().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            let t = target_from_clause(clause, true);
            ops.push(EffectOp::SpeedFlat {
                target: t,
                delta: n,
            });
        }
    }
    if let Some(cap) = re_spd_minus().captures(clause) {
        if let Ok(n) = cap[1].parse::<i32>() {
            let t = target_from_clause(clause, false);
            ops.push(EffectOp::SpeedFlat {
                target: t,
                delta: -n,
            });
        }
    }

    // Explicit stat +/- pct e.g. "物攻和魔攻+70%"
    let mut found_stat_pct = false;
    for cap in re_stat_explicit_pct().captures_iter(clause) {
        let skind = match &cap[1] {
            "物攻" => StatKind::Atk,
            "魔攻" => StatKind::MAtk,
            "物防" => StatKind::Def,
            "魔防" => StatKind::MDef,
            "双攻" | "物攻和魔攻" => StatKind::BothAtk,
            "双防" => StatKind::BothDef,
            "攻防" | "物攻和物防" => StatKind::AtkDef,
            _ => continue,
        };
        let sign = if &cap[2] == "-" { -1.0 } else { 1.0 };
        if let Ok(p) = cap[3].parse::<f64>() {
            let t = target_from_clause(clause, sign > 0.0);
            ops.push(EffectOp::StatPct {
                target: t,
                stat: skind,
                delta_pct: sign * p / 100.0,
            });
            found_stat_pct = true;
        }
    }
    if !found_stat_pct {
        if let Some(cap) = re_stat_pct().captures(clause) {
            if let Some(pct_m) = cap.get(3) {
                if let Ok(p) = pct_m.as_str().parse::<f64>() {
                    let action = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                    let sign = if action == "降低" || action == "减少" {
                        -1.0
                    } else {
                        1.0
                    };
                    let skind = match cap.get(4).map(|m| m.as_str()).unwrap_or("") {
                        "物攻" => StatKind::Atk,
                        "魔攻" => StatKind::MAtk,
                        "物防" => StatKind::Def,
                        "魔防" => StatKind::MDef,
                        "双攻" => StatKind::BothAtk,
                        "双防" => StatKind::BothDef,
                        "攻防" => StatKind::AtkDef,
                        _ => StatKind::BothAtk,
                    };
                    let t = match cap.get(2).map(|m| m.as_str()) {
                        Some("敌方") => TargetSide::EnemySide,
                        Some("自身" | "自己") => TargetSide::SelfSide,
                        _ => target_from_clause(clause, sign > 0.0),
                    };
                    ops.push(EffectOp::StatPct {
                        target: t,
                        stat: skind,
                        delta_pct: sign * p / 100.0,
                    });
                }
            }
        }
    }

    // Debuffs
    if clause.contains("冻结层数翻倍") {
        ops.push(EffectOp::DoubleDebuff {
            target: TargetSide::EnemySide,
            debuff: DebuffKind::Freeze,
        });
    }
    for cap in re_debuff_stacks().captures_iter(clause) {
        if let Ok(n) = cap[1].parse::<u32>() {
            let deb = match &cap[2] {
                "冻结" => DebuffKind::Freeze,
                "中毒" => DebuffKind::Poison,
                "灼烧" => DebuffKind::Burn,
                "萌化" => DebuffKind::Cute,
                _ => continue,
            };
            let t = target_from_clause(clause, false);
            ops.push(EffectOp::ApplyDebuff {
                target: t,
                debuff: deb,
                stacks: n,
            });
        }
    }
    if clause.contains("寄生") {
        ops.push(EffectOp::ApplyDebuff {
            target: TargetSide::EnemySide,
            debuff: DebuffKind::Leech,
            stacks: 1,
        });
    }

    // Marks
    for cap in re_mark_stacks().captures_iter(clause) {
        if let Ok(n) = cap[1].parse::<u32>() {
            let t = target_from_clause(clause, false);
            match &cap[2] {
                "光合印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Photosynthesis,
                    stacks: n,
                }),
                "湿润印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Wet,
                    stacks: n,
                }),
                "攻击印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Attack,
                    stacks: n,
                }),
                "蓄势印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Charge,
                    stacks: n,
                }),
                "风起印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Wind,
                    stacks: n,
                }),
                "龙噬印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Dragon,
                    stacks: n,
                }),
                "蓄电印记" => ops.push(EffectOp::ApplyPositiveMark {
                    target: t,
                    mark: PositiveMark::Spark,
                    stacks: n,
                }),
                "减速印记" => ops.push(EffectOp::ApplyNegativeMark {
                    target: t,
                    mark: NegativeMark::Slow,
                    stacks: n,
                }),
                "棘刺印记" => ops.push(EffectOp::ApplyNegativeMark {
                    target: t,
                    mark: NegativeMark::Thorns,
                    stacks: n,
                }),
                "降灵印记" => ops.push(EffectOp::ApplyNegativeMark {
                    target: t,
                    mark: NegativeMark::SoulDrain,
                    stacks: n,
                }),
                "星陨印记" => ops.push(EffectOp::ApplyNegativeMark {
                    target: t,
                    mark: NegativeMark::Starfall,
                    stacks: n,
                }),
                "中毒印记" => ops.push(EffectOp::ApplyNegativeMark {
                    target: t,
                    mark: NegativeMark::PoisonMark,
                    stacks: n,
                }),
                _ => {}
            }
        }
    }

    // Dispel / Convert
    if clause.contains("驱散敌方") && clause.contains("增益") {
        ops.push(EffectOp::DispelEnemyBuffs);
    }
    if clause.contains("印记转换为三倍的灼烧") {
        ops.push(EffectOp::ConvertEnemyMarksToBurn { mult: 3 });
    } else if clause.contains("驱散双方所有印记") || clause.contains("驱散敌方所有印记") {
        let both = clause.contains("双方");
        let matk = if clause.contains("魔攻+20%") { 0.2 } else { 0.0 };
        let burn = if clause.contains("5层灼烧") { 5 } else { 0 };
        ops.push(EffectOp::DispelAllMarks {
            both_sides: both,
            matk_per_stack: matk,
            burn_per_stack: burn,
        });
    }

    // Weather
    if clause.contains("雨天") {
        ops.push(EffectOp::SetWeather {
            weather: Weather::Rain,
        });
    } else if clause.contains("暴风雪") || clause.contains("雪天") {
        ops.push(EffectOp::SetWeather {
            weather: Weather::Blizzard,
        });
    } else if clause.contains("沙暴") {
        ops.push(EffectOp::SetWeather {
            weather: Weather::Sandstorm,
        });
    }

    // Control & switch
    if let Some(cap) = re_ban_switch().captures(clause) {
        if let Ok(t) = cap[1].parse::<u8>() {
            ops.push(EffectOp::BanSwitch {
                target: TargetSide::EnemySide,
                turns: t,
            });
        }
    }
    if clause.contains("眩晕") {
        ops.push(EffectOp::StunNextTurn {
            target: TargetSide::EnemySide,
        });
    }
    if clause.contains("敌方脱离") {
        ops.push(EffectOp::ForceSwitchOut {
            target: TargetSide::EnemySide,
        });
    } else if clause.contains("自己脱离") || clause.contains("自身脱离") {
        ops.push(EffectOp::ForceSwitchOut {
            target: TargetSide::SelfSide,
        });
    }
    if clause.contains("下一次行动获得先手+1") {
        ops.push(EffectOp::NextTurnPriority { amount: 1 });
    }
    if clause.contains("下一次攻击时，技能威力翻倍") {
        ops.push(EffectOp::NextAtkPowerMult { mult: 2.0 });
    } else if clause.contains("威力变为4倍") && macro_cat == MacroCategory::Status {
        ops.push(EffectOp::NextAtkPowerMult { mult: 4.0 });
    }

    ops
}

pub fn compile_skill(id: usize, raw: &RawSkillRow) -> CompiledSkill {
    let sum = raw.effect_summary.as_str();
    let macro_cat = if raw.category == "防御" || raw.tags.iter().any(|t| t == "defense") {
        MacroCategory::Defense
    } else if matches!(raw.category.as_str(), "物理" | "魔法") {
        MacroCategory::Attack
    } else {
        MacroCategory::Status
    };

    let mut priority = raw.priority;
    if priority == 0 {
        if sum.contains("迅捷") || raw.tags.iter().any(|t| t == "priority") {
            priority = 1;
        } else if let Some(cap) = re_prio_plus().captures(sum) {
            priority = cap[1].parse::<i32>().unwrap_or(1);
        } else if let Some(cap) = re_prio_minus().captures(sum) {
            priority = -cap[1].parse::<i32>().unwrap_or(1);
        }
    }
    let is_swift = sum.contains("迅捷");

    let base_hits = re_hits()
        .captures(sum)
        .and_then(|c| c[1].parse::<i32>().ok())
        .unwrap_or(raw.hits.max(1));
    let is_combo_skill = sum.contains("连击") || raw.tags.iter().any(|t| t == "combo");

    let damage_reduction = if let Some(cap) = re_dr().captures(sum) {
        cap[1]
            .parse::<f64>()
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
            .unwrap_or(0.6)
    } else if macro_cat == MacroCategory::Defense {
        0.65
    } else {
        0.0
    };

    let (base_clause, counter_target, counter_clause) =
        if let Some(cap) = re_counter_split().captures(sum) {
            let full_start = cap.get(0).map(|m| m.start()).unwrap_or(sum.len());
            let ct = match cap.get(1).map(|m| m.as_str()) {
                Some("攻击") => Some(MacroCategory::Attack),
                Some("防御") => Some(MacroCategory::Defense),
                Some("状态") => Some(MacroCategory::Status),
                _ => None,
            };
            let cc = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            (&sum[..full_start], ct, cc)
        } else {
            (sum, None, "")
        };

    let counter_interrupt = counter_clause.contains("打断");
    let counter_reflect =
        counter_clause.contains("威力与被应对技能相等") || counter_clause.contains("反弹");
    let counter_power_mult = if let Some(cap) = re_power_mult().captures(counter_clause) {
        cap[1].parse::<f64>().unwrap_or(1.5)
    } else if let Some(cap) = re_power_pct().captures(counter_clause) {
        1.0 + cap[1].parse::<f64>().unwrap_or(50.0) / 100.0
    } else {
        1.0
    };
    let counter_hits_mult = if counter_clause.contains("连击数翻倍") {
        2
    } else if counter_clause.contains("变为3连击") {
        3
    } else {
        1
    };
    let counter_replaces_base = counter_clause.contains("改为");

    let stat_diff_scaling = if sum.contains("速度比敌方越高") {
        Some(StatDiffKind::Speed)
    } else if sum.contains("物防比敌方越高") {
        Some(StatDiffKind::Defense)
    } else {
        None
    };

    let switch_punish_power = if sum.contains("更换精灵") && sum.contains("威力+100") {
        100
    } else {
        0
    };
    let empty_energy_bonus = if sum.contains("能量耗尽") && sum.contains("威力+120") {
        120
    } else {
        0
    };
    let low_enemy_energy_mult = if sum.contains("敌方能量小于等于2") && sum.contains("5倍") {
        Some((2, 5.0))
    } else {
        None
    };

    let endure_on_counter = counter_clause.contains("保留1生命值");
    let absorb_heal_on_counter = counter_clause.contains("减免的伤害变为回复自己生命");
    let ignore_stat_mods_on_counter = counter_clause.contains("不受自身属性减益");

    let permanent_power_inc = re_perm_power()
        .captures(sum)
        .and_then(|c| c[1].parse::<i32>().ok())
        .unwrap_or(0);
    let permanent_cost_delta = if let Some(cap) = re_perm_cost_minus().captures(sum) {
        -(cap[1].parse::<i32>().unwrap_or(0))
    } else if let Some(cap) = re_perm_cost_plus().captures(sum) {
        cap[1].parse::<i32>().unwrap_or(0)
    } else {
        0
    };

    let base_effects = parse_clause_effects(base_clause, macro_cat);
    let counter_effects = parse_clause_effects(counter_clause, macro_cat);

    let mut compiled = CompiledSkill {
        id,
        name: raw.name.clone(),
        skill_type: raw.skill_type.clone(),
        category: raw.category.clone(),
        macro_cat,
        cost: raw.cost.max(0),
        power: raw.power,
        priority,
        base_hits,
        is_combo_skill,
        is_swift,
        damage_reduction,
        counter_target,
        counter_interrupt,
        counter_reflect,
        counter_power_mult,
        counter_hits_mult,
        counter_replaces_base,
        stat_diff_scaling,
        switch_punish_power,
        empty_energy_bonus,
        low_enemy_energy_mult,
        endure_on_counter,
        absorb_heal_on_counter,
        permanent_power_inc,
        permanent_cost_delta,
        ignore_stat_mods_on_counter,
        base_effects,
        counter_effects,
    };

    apply_curated_overrides(&mut compiled);
    compiled
}

fn apply_curated_overrides(sk: &mut CompiledSkill) {
    match sk.name.as_str() {
        "音波弹" => {
            sk.base_hits = 1;
            sk.is_combo_skill = true;
        }
        "热身运动" => {
            sk.base_effects = vec![EffectOp::AddCombo { amount: 3 }];
        }
        "羽翼庇护" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.priority = 1;
            sk.damage_reduction = 0.70;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::AddCombo { amount: 2 }];
        }
        "快速移动" => {
            sk.counter_target = Some(MacroCategory::Defense);
            sk.counter_replaces_base = true;
            sk.base_effects = vec![EffectOp::SpeedFlat {
                target: TargetSide::SelfSide,
                delta: 80,
            }];
            sk.counter_effects = vec![EffectOp::SpeedFlat {
                target: TargetSide::SelfSide,
                delta: 160,
            }];
        }
        "当头棒喝" => {
            sk.switch_punish_power = 100;
        }
        "固守反击" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.priority = 1;
            sk.damage_reduction = 0.70;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::StatPct {
                target: TargetSide::SelfSide,
                stat: StatKind::BothAtk,
                delta_pct: 0.40,
            }];
        }
        "吓退" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.60;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::ForceSwitchOut {
                target: TargetSide::EnemySide,
            }];
        }
        "听桥" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.60;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_reflect = true;
        }
        "截拳" => {
            sk.counter_target = Some(MacroCategory::Status);
            sk.counter_interrupt = true;
            sk.counter_effects = vec![EffectOp::GainEnergy {
                target: TargetSide::SelfSide,
                amount: 2,
            }];
        }
        "闪击" => {
            sk.stat_diff_scaling = Some(StatDiffKind::Speed);
        }
        "鸣沙陷阱" => {
            sk.stat_diff_scaling = Some(StatDiffKind::Defense);
        }
        "星陨降临" => {
            sk.base_effects = vec![EffectOp::ApplyNegativeMark {
                target: TargetSide::EnemySide,
                mark: NegativeMark::Starfall,
                stacks: 3,
            }];
        }
        "速冻印记" => {
            sk.base_effects = vec![
                EffectOp::ApplyNegativeMark {
                    target: TargetSide::EnemySide,
                    mark: NegativeMark::Slow,
                    stacks: 2,
                },
                EffectOp::ApplyDebuff {
                    target: TargetSide::EnemySide,
                    debuff: DebuffKind::Freeze,
                    stacks: 2,
                },
            ];
        }
        "怨念" => {
            sk.base_effects = vec![EffectOp::GainEnergy {
                target: TargetSide::EnemySide,
                amount: -2,
            }];
        }
        "暗影突袭" => {
            sk.priority = 1;
        }
        "炽热冲锋" => {
            sk.base_effects = vec![EffectOp::ApplyDebuff {
                target: TargetSide::EnemySide,
                debuff: DebuffKind::Burn,
                stacks: 2,
            }];
        }
        "爆裂火球" => {
            sk.base_effects = vec![EffectOp::ApplyDebuff {
                target: TargetSide::EnemySide,
                debuff: DebuffKind::Burn,
                stacks: 1,
            }];
        }
        "光能聚集" => {
            sk.permanent_power_inc = 30;
        }
        "穿膛" => {
            sk.low_enemy_energy_mult = Some((2, 5.0));
        }
        "触底强击" => {
            sk.empty_energy_bonus = 120;
        }
        "血气" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.60;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.endure_on_counter = true;
        }
        "无畏之心" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 1.0;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.absorb_heal_on_counter = true;
            sk.permanent_cost_delta = 2;
        }
        "冰荆棘" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.70;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::DoubleDebuff {
                target: TargetSide::EnemySide,
                debuff: DebuffKind::Freeze,
            }];
        }
        "防反" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.70;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::StatPct {
                target: TargetSide::SelfSide,
                stat: StatKind::BothAtk,
                delta_pct: 0.70,
            }];
        }
        "热身" => {
            sk.counter_target = Some(MacroCategory::Defense);
            sk.counter_replaces_base = true;
            sk.base_effects = vec![EffectOp::NextAtkPowerMult { mult: 2.0 }];
            sk.counter_effects = vec![EffectOp::NextAtkPowerMult { mult: 4.0 }];
        }
        "极速冷冻" => {
            sk.counter_target = Some(MacroCategory::Defense);
            sk.counter_replaces_base = true;
            sk.base_effects = vec![EffectOp::TempCostPenalty {
                target: TargetSide::EnemySide,
                amount: 2,
            }];
            sk.counter_effects = vec![EffectOp::TempCostPenalty {
                target: TargetSide::EnemySide,
                amount: 4,
            }];
        }
        "摇篮曲" => {
            sk.counter_target = Some(MacroCategory::Defense);
            sk.counter_interrupt = true;
            sk.base_effects = vec![EffectOp::TempCostPenalty {
                target: TargetSide::EnemySide,
                amount: 3,
            }];
            sk.counter_effects = vec![EffectOp::StunNextTurn {
                target: TargetSide::EnemySide,
            }];
        }
        "盛开" => {
            sk.counter_target = Some(MacroCategory::Defense);
            sk.counter_replaces_base = true;
            sk.base_effects = vec![EffectOp::AddGlobalPowerBonus { amount: 30 }];
            sk.counter_effects = vec![EffectOp::AddGlobalPowerBonus { amount: 60 }];
        }
        "移花接木" => {
            sk.base_effects = vec![
                EffectOp::HealPct {
                    target: TargetSide::SelfSide,
                    pct: 0.15,
                },
                EffectOp::ForceSwitchOut {
                    target: TargetSide::SelfSide,
                },
            ];
        }
        "泡沫幻影" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.80;
            sk.counter_target = Some(MacroCategory::Attack);
            sk.counter_effects = vec![EffectOp::ForceSwitchOut {
                target: TargetSide::SelfSide,
            }];
        }
        "小偷小摸" => {
            sk.base_effects = vec![EffectOp::StealEnergy { amount: 3 }];
        }
        "求雨" => {
            sk.base_effects = vec![EffectOp::SetWeather {
                weather: Weather::Rain,
            }];
        }
        "防御" => {
            sk.macro_cat = MacroCategory::Defense;
            sk.damage_reduction = 0.70;
            sk.counter_target = Some(MacroCategory::Attack);
        }
        "毒针" => {
            sk.base_effects = vec![EffectOp::ApplyDebuff {
                target: TargetSide::EnemySide,
                debuff: DebuffKind::Poison,
                stacks: 1,
            }];
        }
        "棘刺" => {
            sk.base_effects = vec![EffectOp::ApplyNegativeMark {
                target: TargetSide::EnemySide,
                mark: NegativeMark::Thorns,
                stacks: 1,
            }];
        }
        "光合作用" => {
            sk.base_effects = vec![EffectOp::ApplyPositiveMark {
                target: TargetSide::SelfSide,
                mark: PositiveMark::Photosynthesis,
                stacks: 1,
            }];
        }
        "主场优势" => {
            sk.base_effects = vec![EffectOp::ApplyPositiveMark {
                target: TargetSide::SelfSide,
                mark: PositiveMark::Attack,
                stacks: 1,
            }];
        }
        "冰刺" => {
            sk.counter_target = Some(MacroCategory::Status);
            sk.counter_effects = vec![EffectOp::BanSwitch {
                target: TargetSide::EnemySide,
                turns: 2,
            }];
        }
        _ => {}
    }
}

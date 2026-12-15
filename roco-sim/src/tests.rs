use crate::agents::{Agent, HeuristicAgent, NeuralAgent, RandomAgent, SearchAgent};
use crate::data::{resolve_data_dir, SimDatabase, TeamSlotSpec};
use crate::effects::{MacroCategory, NegativeMark, PositiveMark, StatDiffKind};
use crate::engine::{step, SimConfig};
use crate::mcts::{ISMctsAgent, NeuralMctsAgent};
use crate::nn::PolicyValueNet;
use std::sync::Arc;
use crate::math::{
    compute_stats, freeze_lethal_threshold, starfall_execute_damage, stat_diff_ladder_power,
    type_multiplier, BaseStats, ResistRule, PVP_LEVEL,
};
use crate::state::{Action, BattleState, Side, TurnEvent, TurnPhase, OBS_DIM};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

fn slot(pet: &str, skills: &[&str]) -> TeamSlotSpec {
    TeamSlotSpec {
        pet_name: pet.to_string(),
        nature: "平衡".to_string(),
        ivs: vec!["hp".into(), "matk".into(), "spd".into()],
        skills: skills.iter().map(|s| s.to_string()).collect(),
        bloodline: String::new(),
    }
}

#[test]
fn test_db_loads_and_compiles_all_skills() {
    let db = SimDatabase::load_default().expect("DB load failed");
    assert!(db.pets.len() >= 600, "pets={}", db.pets.len());
    assert!(db.skills.len() >= 600, "skills={}", db.skills.len());

    let sound = &db.skills[db.skill_id("音波弹").unwrap()];
    assert_eq!(sound.cost, 1);
    assert!(sound.is_combo_skill);
    assert_eq!(sound.macro_cat, MacroCategory::Attack);

    let wing = &db.skills[db.skill_id("羽翼庇护").unwrap()];
    assert_eq!(wing.macro_cat, MacroCategory::Defense);
    assert!((wing.damage_reduction - 0.70).abs() < 1e-6);
    assert_eq!(wing.counter_target, Some(MacroCategory::Attack));

    let quick = &db.skills[db.skill_id("快速移动").unwrap()];
    assert_eq!(quick.counter_target, Some(MacroCategory::Defense));
    assert!(quick.counter_replaces_base);

    let punish = &db.skills[db.skill_id("当头棒喝").unwrap()];
    assert_eq!(punish.switch_punish_power, 100);

    let ice_spike = &db.skills[db.skill_id("冰刺").unwrap()];
    assert_eq!(ice_spike.counter_target, Some(MacroCategory::Status));

    let feather = &db.skills[db.skill_id("羽毛舞").unwrap()];
    assert!(feather.is_swift);

    let flash = &db.skills[db.skill_id("闪击").unwrap()];
    assert_eq!(flash.stat_diff_scaling, Some(StatDiffKind::Speed));
}

#[test]
fn test_formula_v3_math_and_ladder() {
    let db = SimDatabase::load_default().expect("DB load failed");

    // roco-claude verified example: base 100, iv 10, timid (+spd 1.2) -> 234
    let base = BaseStats {
        hp: 100,
        atk: 100,
        matk: 100,
        def: 100,
        mdef: 100,
        spd: 100,
    };
    let st = compute_stats(&base, PVP_LEVEL, "胆小", &["spd".into()]);
    assert_eq!(st.spd, 234);

    assert_eq!(
        type_multiplier(&db.type_chart, "光", &["幽".into()], ResistRule::Multiplicative),
        2.0
    );
    assert_eq!(
        type_multiplier(
            &db.type_chart,
            "火",
            &["草".into(), "冰".into()],
            ResistRule::Multiplicative
        ),
        3.0
    );
    assert_eq!(
        type_multiplier(
            &db.type_chart,
            "草",
            &["火".into(), "龙".into()],
            ResistRule::Multiplicative
        ),
        0.25
    );
    assert!(
        (type_multiplier(
            &db.type_chart,
            "草",
            &["火".into(), "龙".into()],
            ResistRule::Harmonic
        ) - (1.0 / 3.0))
            .abs()
            < 1e-6
    );

    assert_eq!(stat_diff_ladder_power(-5), 60);
    assert_eq!(stat_diff_ladder_power(0), 100);
    assert_eq!(stat_diff_ladder_power(15), 130);
    assert_eq!(stat_diff_ladder_power(120), 200);

    assert_eq!(starfall_execute_damage(1), 1);
    assert_eq!(starfall_execute_damage(10), 316);
    assert_eq!(freeze_lethal_threshold(400, 5), 100);
}

#[test]
fn test_waterfall_switch_hazards_and_switch_punish() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(1);

    let t1 = vec![
        slot("音速犬", &["当头棒喝", "炽热冲锋"]),
        slot("贝古斯", &["固守反击"]),
    ];
    let t2 = vec![
        slot("鸭吉吉", &["音波弹", "快速移动"]),
        slot("卡瓦重", &["水柱喷射"]),
    ];

    // Case A: P2 stays in while P1 uses 当头棒喝
    let mut s_stay = BattleState::new(&db, &t1, &t2).unwrap();
    step(
        &mut s_stay,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    let stay_dmg = s_stay.teams[1].pets[0].max_hp - s_stay.teams[1].pets[0].hp;

    // Case B: P2 switches to 卡瓦重 while P1 uses 当头棒喝 (+100 power!) with 棘刺印记
    let mut s_sw = BattleState::new(&db, &t1, &t2).unwrap();
    s_sw.teams[1].marks.add_negative(NegativeMark::Thorns, 1);
    let res = step(
        &mut s_sw,
        Action::UseSkill(0),
        Action::Switch(1),
        &db,
        &cfg,
        &mut rng,
    );
    assert!(res
        .events
        .iter()
        .any(|e| matches!(e, TurnEvent::HazardDamage { source: "棘刺印记", .. })));
    let kawa_dmg = s_sw.teams[1].pets[1].max_hp - s_sw.teams[1].pets[1].hp;
    assert!(kawa_dmg > stay_dmg, "kawa_dmg={kawa_dmg} <= stay_dmg={stay_dmg}");

    // Case C: 降灵印记 replaces 棘刺印记 (1 negative mark rule) and drains 1 energy on switch-in
    let mut s_soul = BattleState::new(&db, &t1, &t2).unwrap();
    s_soul.teams[1].marks.add_negative(NegativeMark::Thorns, 1);
    s_soul.teams[1]
        .marks
        .add_negative(NegativeMark::SoulDrain, 1);
    assert_eq!(s_soul.teams[1].marks.neg_stacks(NegativeMark::Thorns), 0);
    let res_soul = step(
        &mut s_soul,
        Action::GatherEnergy,
        Action::Switch(1),
        &db,
        &cfg,
        &mut rng,
    );
    assert!(res_soul
        .events
        .iter()
        .any(|e| matches!(e, TurnEvent::HazardDamage { source: "降灵印记", .. })));
    assert_eq!(s_soul.teams[1].active_pet().energy, 9);
}

#[test]
fn test_swift_auto_cast_on_switch_in() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(2);

    let t1 = vec![
        slot("贝古斯", &["固守反击"]),
        slot("鸭吉吉", &["翼击", "音波弹"]),
    ];
    let t2 = vec![slot("丽莎布布", &["光能聚集"])];

    let mut state = BattleState::new(&db, &t1, &t2).unwrap();
    let res = step(
        &mut state,
        Action::Switch(1),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );

    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, TurnEvent::SwiftTrigger { skill_name, .. } if skill_name == "翼击")),
        "expected SwiftTrigger for 翼击, got {:?}",
        res.events
    );
    // 翼击 hit 丽莎布布 in the same turn as switch!
    assert!(state.teams[1].active_pet().hp < state.teams[1].active_pet().max_hp);
}

#[test]
fn test_counter_priority_interrupt_and_defense_cd() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(3);

    // Slow 锤头怪 with 截拳 (counter Status + interrupt) vs fast 鸭吉吉 using 热身运动 (Status)
    let t1 = vec![slot("锤头怪", &["截拳", "防御"])];
    let t2 = vec![slot("鸭吉吉", &["热身运动", "音波弹"])];

    let mut state = BattleState::new(&db, &t1, &t2).unwrap();
    let res = step(
        &mut state,
        Action::UseSkill(0), // 截拳
        Action::UseSkill(0), // 热身运动
        &db,
        &cfg,
        &mut rng,
    );
    assert!(
        res.events
            .iter()
            .any(|e| matches!(e, TurnEvent::Interrupted { side: Side::P2, .. })),
        "expected P2 interrupted by 截拳: {:?}",
        res.events
    );
    assert_eq!(state.teams[1].active_pet().combo_bonus, 0);

    // Now P1 uses 防御 -> defense_on_cd becomes true next turn, disabling Defense in legal_actions
    step(
        &mut state,
        Action::UseSkill(1), // 防御
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(state.teams[0].active_pet().defense_on_cd);
    let mask = state.legal_actions(Side::P1, &db);
    assert!(!mask[1], "Defense skill slot 1 should be disabled while on CD");

    // Next turn P1 uses 截拳 -> defense_on_cd clears
    step(
        &mut state,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(!state.teams[0].active_pet().defense_on_cd);
}

#[test]
fn test_freeze_immediate_ko_and_dot_phase6() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(4);

    // 1. Freeze immediate execution in Phase 4.1 + Ice immunity
    let t1 = vec![slot("鸭吉吉", &["音波弹", "星陨降临", "光合作用"])];
    let t2 = vec![
        slot("丽莎布布", &["光能聚集"]),
        slot("卡瓦重", &["水柱喷射"]),
    ];
    let mut state = BattleState::new(&db, &t1, &t2).unwrap();
    // Set P2 丽莎布布 HP just above 10% and give 4 stacks of Freeze (20% threshold) -> hit triggers immediate KO!
    let max_hp = state.teams[1].active_pet().max_hp;
    state.teams[1].active_pet_mut().hp = (max_hp as f64 * 0.18) as i32;
    state.teams[1].active_pet_mut().debuffs.freeze = 4;

    let res = step(
        &mut state,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(!state.teams[1].pets[0].alive);
    assert!(matches!(
        state.phase,
        TurnPhase::ForcedSwitch {
            p1_needs: false,
            p2_needs: true
        }
    ));
    let _ = res;

    // 2. Burn, Poison, Leech Phase 6 ticks + Photosynthesis Phase 7 + single-mark replacement + Starfall detonate
    let mut s2 = BattleState::new(&db, &t1, &t2).unwrap();
    s2.teams[0]
        .marks
        .add_positive(PositiveMark::Photosynthesis, 1);
    s2.teams[0].active_pet_mut().energy = 5;
    s2.teams[1].active_pet_mut().debuffs.burn = 2;
    s2.teams[1].active_pet_mut().debuffs.poison = 1;
    s2.teams[1].marks.add_negative(NegativeMark::Starfall, 5);
    // Replace negative mark with Thorns -> only 1 negative mark exists!
    s2.teams[1].marks.add_negative(NegativeMark::Thorns, 1);
    assert_eq!(s2.teams[1].marks.neg_stacks(NegativeMark::Starfall), 0);
    assert_eq!(s2.teams[1].marks.neg_stacks(NegativeMark::Thorns), 1);

    // Re-add Starfall(5) and hit with non-幻 音波弹 -> Starfall detonates!
    s2.teams[1].marks.add_negative(NegativeMark::Starfall, 5);
    let r2 = step(
        &mut s2,
        Action::UseSkill(0), // 音波弹 (普通系 -> detonates Starfall)
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(
        r2.events
            .iter()
            .any(|e| matches!(e, TurnEvent::Damage { source, .. } if source.contains("星陨引爆"))),
        "expected Starfall detonation: {:?}",
        r2.events
    );
    assert_eq!(s2.teams[1].marks.neg_stacks(NegativeMark::Starfall), 0);
    // Burn decayed from 2 -> 1 in Phase 6
    assert_eq!(s2.teams[1].active_pet().debuffs.burn, 1);
    // P1 started with 5 energy, spent 1 on 音波弹, gained +1 from 光合印记 = 5
    assert_eq!(s2.teams[0].active_pet().energy, 5);
}

#[test]
fn test_wish_impact_and_gather_energy() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(5);

    let t1 = vec![slot("鸭吉吉", &["音波弹"])];
    let t2 = vec![slot("贝古斯", &["固守反击"])];
    let mut state = BattleState::new(&db, &t1, &t2).unwrap();
    state.teams[0].active_pet_mut().energy = 4;

    // Part 1: GatherEnergy is NOT a Status skill, so WishImpact must NOT counter it
    let res = step(
        &mut state,
        Action::WishImpact,
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(res.events.iter().any(|e| matches!(
        e,
        TurnEvent::WishImpact {
            countered: false,
            ..
        }
    )));
    let dmg_normal = res
        .events
        .iter()
        .find_map(|e| match e {
            TurnEvent::Damage { amount, .. } => Some(*amount),
            _ => None,
        })
        .expect("expected normal WishImpact damage");
    // P2 gained +5 energy (10 capped)
    assert_eq!(state.teams[1].active_pet().energy, 10);
    // WishImpact used 1 charge & put on cooldown
    assert_eq!(state.teams[0].wish_uses_left, 1);
    assert!(state.teams[0].wish_cd > 0);
    assert!(!state.legal_actions(Side::P1, &db)[11]);

    // Part 2: True Status skill (热身运动) triggers WishImpact counter 2.5x (80 -> 200 power)
    let t1_c = vec![slot("鸭吉吉", &["音波弹"])];
    let t2_c = vec![slot("贝古斯", &["热身运动"])];
    let mut state_c = BattleState::new(&db, &t1_c, &t2_c).unwrap();
    state_c.teams[0].active_pet_mut().energy = 4;
    let res_c = step(
        &mut state_c,
        Action::WishImpact,
        Action::UseSkill(0),
        &db,
        &cfg,
        &mut rng,
    );
    assert!(res_c.events.iter().any(|e| matches!(
        e,
        TurnEvent::WishImpact {
            countered: true,
            ..
        }
    )));
    let dmg_countered = res_c
        .events
        .iter()
        .find_map(|e| match e {
            TurnEvent::Damage { amount, .. } => Some(*amount),
            _ => None,
        })
        .expect("expected countered WishImpact damage");
    assert!(
        dmg_countered >= (dmg_normal as f64 * 2.3) as i32,
        "countered WishImpact dmg ({dmg_countered}) should be ~2.5x normal ({dmg_normal})"
    );
}

#[test]
fn test_forced_switch_and_double_ko_determinism() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig::default();

    let run_once = |seed: u64| -> (Option<Side>, u32, [u8; 2]) {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        let t1 = db.default_meta_team_a();
        let t2 = db.default_meta_team_b();
        let mut st = BattleState::new(&db, &t1, &t2).unwrap();
        let mut a1 = HeuristicAgent;
        let mut a2 = HeuristicAgent;
        for _ in 0..250 {
            if matches!(st.phase, TurnPhase::Finished { .. }) {
                break;
            }
            let act1 = a1.select_action(&st, Side::P1, &db, &cfg, &mut rng);
            let act2 = a2.select_action(&st, Side::P2, &db, &cfg, &mut rng);
            let _ = step(&mut st, act1, act2, &db, &cfg, &mut rng);
        }
        let w = match st.phase {
            TurnPhase::Finished { winner } => winner,
            _ => None,
        };
        (w, st.turn, st.magic_left)
    };

    let r1 = run_once(777);
    let r2 = run_once(777);
    assert_eq!(r1, r2, "Identical seeds must produce bit-identical results");

    // Also test simultaneous double ForcedSwitch
    let mut rng = ChaCha8Rng::seed_from_u64(9);
    let t1 = vec![slot("鸭吉吉", &["音波弹"]), slot("贝古斯", &["固守反击"])];
    let t2 = vec![slot("星光熠熠", &["雷暴"]), slot("卡瓦重", &["水柱喷射"])];
    let mut st = BattleState::new(&db, &t1, &t2).unwrap();
    st.teams[0].active_pet_mut().hp = 1;
    st.teams[0].active_pet_mut().debuffs.poison = 2;
    st.teams[1].active_pet_mut().hp = 1;
    st.teams[1].active_pet_mut().debuffs.poison = 2;
    step(
        &mut st,
        Action::GatherEnergy,
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert_eq!(
        st.phase,
        TurnPhase::ForcedSwitch {
            p1_needs: true,
            p2_needs: true
        }
    );
    step(
        &mut st,
        Action::Switch(1),
        Action::Switch(1),
        &db,
        &cfg,
        &mut rng,
    );
    assert_eq!(st.phase, TurnPhase::Simultaneous);
    assert_eq!(st.teams[0].active, 1);
    assert_eq!(st.teams[1].active, 1);
}

#[test]
fn test_observation_imperfect_info_and_feature_vec() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let t1 = db.default_meta_team_a();
    let t2 = db.default_meta_team_b();
    let state = BattleState::new(&db, &t1, &t2).unwrap();

    let obs = state.observe(Side::P1, &db);
    assert!(obs.opp_revealed_skills.is_empty());
    assert_eq!(obs.opp_revealed_bench.len(), 1); // Only active lead revealed
    assert_eq!(obs.opp_alive_count, 6);

    let vec = obs.to_feature_vec();
    assert_eq!(vec.len(), OBS_DIM);
    assert!(vec.iter().all(|x| x.is_finite()));
}

#[test]
fn test_arena_search_beats_random_and_heuristic() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig::default();
    let mut rng = ChaCha8Rng::seed_from_u64(123);

    let mut run_matchup =
        |p1: &mut dyn Agent, p2: &mut dyn Agent, games: usize, random_teams: bool| -> usize {
            let mut p1_wins = 0usize;
            for _ in 0..games {
                let (t1, t2) = if random_teams {
                    (
                        db.random_valid_team(&mut rng, 6),
                        db.random_valid_team(&mut rng, 6),
                    )
                } else {
                    (db.default_meta_team_a(), db.default_meta_team_a())
                };
                let mut st = BattleState::new(&db, &t1, &t2).unwrap();
                for _ in 0..250 {
                    if matches!(st.phase, TurnPhase::Finished { .. }) {
                        break;
                    }
                    let a1 = p1.select_action(&st, Side::P1, &db, &cfg, &mut rng);
                    let a2 = p2.select_action(&st, Side::P2, &db, &cfg, &mut rng);
                    let res = step(&mut st, a1, a2, &db, &cfg, &mut rng);
                    if res.done {
                        break;
                    }
                }
                if matches!(
                    st.phase,
                    TurnPhase::Finished {
                        winner: Some(Side::P1)
                    }
                ) {
                    p1_wins += 1;
                }
            }
            p1_wins
        };

    let mut heur = HeuristicAgent;
    let mut rand_a = RandomAgent;
    let heur_vs_rand = run_matchup(&mut heur, &mut rand_a, 30, true);
    assert!(
        heur_vs_rand >= 24,
        "HeuristicAgent should beat RandomAgent >=80% (got {heur_vs_rand}/30)"
    );

    let mut search = SearchAgent::default();
    let search_vs_rand = run_matchup(&mut search, &mut rand_a, 30, true);
    assert!(
        search_vs_rand >= 27,
        "SearchAgent should beat RandomAgent >=90% (got {search_vs_rand}/30)"
    );

    let search_vs_heur_mirror = run_matchup(&mut search, &mut heur, 20, false);
    assert!(
        search_vs_heur_mirror >= 12,
        "SearchAgent should beat HeuristicAgent >=60% on mirror meta (got {search_vs_heur_mirror}/20)"
    );

    let search_vs_heur_rand = run_matchup(&mut search, &mut heur, 40, true);
    assert!(
        search_vs_heur_rand >= 21,
        "SearchAgent should beat HeuristicAgent >50% on random teams (got {search_vs_heur_rand}/40)"
    );
}

#[test]
fn test_traits_power_defense_heal_and_super_effective() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig {
        deterministic_roll: true,
        ..Default::default()
    };
    let mut rng = ChaCha8Rng::seed_from_u64(31);

    // 1. 鸭吉吉 国王威严 (cost<=1 -> 1.5x) & 贝古斯 坚固甲壳 (0.85x dmg taken)
    let t_duck = vec![slot("鸭吉吉", &["音波弹"])];
    let t_tank = vec![slot("贝古斯", &["固守反击"])];
    let t_neutral = vec![slot("卡瓦重", &["水柱喷射"])];

    let mut s_duck = BattleState::new(&db, &t_duck, &t_neutral).unwrap();
    let mut s_no_trait = BattleState::new(&db, &t_duck, &t_neutral).unwrap();
    s_no_trait.teams[0].active_pet_mut().trait_effects.clear();
    step(
        &mut s_duck,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    step(
        &mut s_no_trait,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    let dmg_with_trait = s_duck.teams[1].active_pet().max_hp - s_duck.teams[1].active_pet().hp;
    let dmg_no_trait =
        s_no_trait.teams[1].active_pet().max_hp - s_no_trait.teams[1].active_pet().hp;
    assert!(
        dmg_with_trait > dmg_no_trait,
        "国王威严 should boost cost-1 音波弹: {dmg_with_trait} vs {dmg_no_trait}"
    );

    // 2. 贝古斯 坚固甲壳 reduces incoming damage
    let mut s_shell = BattleState::new(&db, &t_duck, &t_tank).unwrap();
    let mut s_noshell = BattleState::new(&db, &t_duck, &t_tank).unwrap();
    s_noshell.teams[1].active_pet_mut().trait_effects.clear();
    step(
        &mut s_shell,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    step(
        &mut s_noshell,
        Action::UseSkill(0),
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    let dmg_shell = s_shell.teams[1].active_pet().max_hp - s_shell.teams[1].active_pet().hp;
    let dmg_noshell = s_noshell.teams[1].active_pet().max_hp - s_noshell.teams[1].active_pet().hp;
    assert!(
        dmg_shell < dmg_noshell,
        "坚固甲壳 should reduce incoming damage: {dmg_shell} vs {dmg_noshell}"
    );

    // 3. 古卷执政官 星陨秘术 +1 Starfall stack & 丽莎布布 光合吸收 end-of-turn 5% heal
    let t_lisa = vec![slot("丽莎布布", &["光能聚集"])];
    let t_archon = vec![slot("古卷执政官", &["星陨降临"])];
    let mut s_lisa = BattleState::new(&db, &t_lisa, &t_archon).unwrap();
    let lisa_max = s_lisa.teams[0].active_pet().max_hp;
    step(
        &mut s_lisa,
        Action::GatherEnergy,
        Action::UseSkill(0), // 星陨降临 (3 + 1 from 星陨秘术 = 4 stacks)
        &db,
        &cfg,
        &mut rng,
    );
    assert_eq!(
        s_lisa.teams[0].marks.neg_stacks(NegativeMark::Starfall),
        4,
        "星陨秘术 should add +1 extra Starfall stack"
    );

    let mut s_heal = BattleState::new(&db, &t_lisa, &t_archon).unwrap();
    s_heal.teams[0].active_pet_mut().hp = lisa_max - 100;
    step(
        &mut s_heal,
        Action::GatherEnergy,
        Action::GatherEnergy,
        &db,
        &cfg,
        &mut rng,
    );
    assert!(
        s_heal.teams[0].active_pet().hp > lisa_max - 100,
        "光合吸收 should heal 丽莎布布 at end of turn"
    );
}

#[test]
fn test_ismcts_beats_random_and_heuristic() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig::default();
    let mut rng = ChaCha8Rng::seed_from_u64(2026);

    let mut run_matchup =
        |p1: &mut dyn Agent, p2: &mut dyn Agent, games: usize, random_teams: bool| -> usize {
            let mut p1_wins = 0usize;
            for _ in 0..games {
                let (t1, t2) = if random_teams {
                    (
                        db.random_valid_team(&mut rng, 6),
                        db.random_valid_team(&mut rng, 6),
                    )
                } else {
                    (db.default_meta_team_a(), db.default_meta_team_a())
                };
                let mut st = BattleState::new(&db, &t1, &t2).unwrap();
                for _ in 0..250 {
                    if matches!(st.phase, TurnPhase::Finished { .. }) {
                        break;
                    }
                    let a1 = p1.select_action(&st, Side::P1, &db, &cfg, &mut rng);
                    let a2 = p2.select_action(&st, Side::P2, &db, &cfg, &mut rng);
                    let res = step(&mut st, a1, a2, &db, &cfg, &mut rng);
                    if res.done {
                        break;
                    }
                }
                if matches!(
                    st.phase,
                    TurnPhase::Finished {
                        winner: Some(Side::P1)
                    }
                ) {
                    p1_wins += 1;
                }
            }
            p1_wins
        };

    let mut mcts = ISMctsAgent::default();
    let mut rand_a = RandomAgent;
    let mut heur = HeuristicAgent;

    let vs_rand = run_matchup(&mut mcts, &mut rand_a, 20, true);
    assert!(
        vs_rand >= 18,
        "ISMctsAgent should beat RandomAgent >=90% (got {vs_rand}/20)"
    );

    let vs_mirror = run_matchup(&mut mcts, &mut heur, 20, false);
    assert!(
        vs_mirror >= 15,
        "ISMctsAgent should beat HeuristicAgent >=75% on mirror (got {vs_mirror}/20)"
    );

    let vs_heur_rand = run_matchup(&mut mcts, &mut heur, 40, true);
    assert!(
        vs_heur_rand >= 23,
        "ISMctsAgent should beat HeuristicAgent >=58% on random teams (got {vs_heur_rand}/40)"
    );
}

#[test]
fn test_neural_net_loads_and_beats_random() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig::default();
    let mut rng = ChaCha8Rng::seed_from_u64(314);

    let net = Arc::new(PolicyValueNet::load_default().expect("Failed to load pvp_policy_value.json"));
    let onnx_path = resolve_data_dir()
        .join("models")
        .join("pvp_policy_value.onnx");
    let meta = std::fs::metadata(&onnx_path).expect("pvp_policy_value.onnx missing");
    assert!(
        meta.len() > 50_000,
        "expected ONNX model > 50 KB, got {} bytes",
        meta.len()
    );

    let t1 = db.default_meta_team_a();
    let t2 = db.default_meta_team_b();
    let st = BattleState::new(&db, &t1, &t2).unwrap();
    let feat = st.observe(Side::P1, &db).to_feature_vec();
    let (logits, val) = net.forward(&feat);
    assert!(logits.iter().all(|x| x.is_finite()));
    assert!(val.is_finite() && (-1.0..=1.0).contains(&val));

    let mut neural = NeuralAgent::new(net, 0.0);
    let mut rand_a = RandomAgent;
    let mut wins = 0usize;
    for _ in 0..30 {
        let rt1 = db.random_valid_team(&mut rng, 6);
        let rt2 = db.random_valid_team(&mut rng, 6);
        let mut s = BattleState::new(&db, &rt1, &rt2).unwrap();
        for _ in 0..250 {
            if matches!(s.phase, TurnPhase::Finished { .. }) {
                break;
            }
            let a1 = neural.select_action(&s, Side::P1, &db, &cfg, &mut rng);
            let a2 = rand_a.select_action(&s, Side::P2, &db, &cfg, &mut rng);
            let res = step(&mut s, a1, a2, &db, &cfg, &mut rng);
            if res.done {
                break;
            }
        }
        if matches!(
            s.phase,
            TurnPhase::Finished {
                winner: Some(Side::P1)
            }
        ) {
            wins += 1;
        }
    }
    assert!(
        wins >= 26,
        "NeuralAgent should beat RandomAgent >=85% (got {wins}/30)"
    );
}

#[test]
fn test_neural_mcts_runs_and_beats_random() {
    let db = SimDatabase::load_default().expect("DB load failed");
    let cfg = SimConfig::default();
    let mut rng = ChaCha8Rng::seed_from_u64(271);

    let net = Arc::new(PolicyValueNet::load_default().expect("Failed to load pvp_policy_value.json"));
    let mut nmcts = NeuralMctsAgent::new(ISMctsAgent::new(2, 16, 3, 1.4, 0.0), net);
    let mut rand_a = RandomAgent;

    let mut wins = 0usize;
    for _ in 0..20 {
        let rt1 = db.random_valid_team(&mut rng, 6);
        let rt2 = db.random_valid_team(&mut rng, 6);
        let mut s = BattleState::new(&db, &rt1, &rt2).unwrap();
        for _ in 0..250 {
            if matches!(s.phase, TurnPhase::Finished { .. }) {
                break;
            }
            let a1 = nmcts.select_action(&s, Side::P1, &db, &cfg, &mut rng);
            let a2 = rand_a.select_action(&s, Side::P2, &db, &cfg, &mut rng);
            let res = step(&mut s, a1, a2, &db, &cfg, &mut rng);
            if res.done {
                break;
            }
        }
        if matches!(
            s.phase,
            TurnPhase::Finished {
                winner: Some(Side::P1)
            }
        ) {
            wins += 1;
        }
    }
    assert!(
        wins >= 18,
        "NeuralMctsAgent should beat RandomAgent >=90% (got {wins}/20)"
    );
}

#[test]
fn test_custom_matchup_and_team_magic() {
    use crate::data::CustomMatchupConfig;

    let db = SimDatabase::load_default().expect("DB load failed");
    let mut rng = ChaCha8Rng::seed_from_u64(1234);

    let cfg = CustomMatchupConfig {
        p1_team: vec![TeamSlotSpec {
            pet_name: "鸭吉吉".into(),
            nature: "胆小".into(),
            ivs: vec!["hp".into(), "matk".into(), "spd".into()],
            skills: vec!["音波弹".into()],
            bloodline: String::new(),
        }],
        p2_team: vec![],
        p1_magic: "进化之力".into(),
        p2_magic: "愿力强化".into(),
    };

    let (t1, t2, m1, m2) = db.resolve_matchup(&cfg, &mut rng);
    assert_eq!(t1.len(), 1);
    assert_eq!(t1[0].skills.len(), 4, "Missing skills should auto-complete to 4");
    assert_eq!(t2.len(), 6, "Empty opponent side should auto-fill 6 random pets");
    assert_eq!(m1, "进化之力");
    assert_eq!(m2, "愿力强化");

    let base_state = BattleState::new_with_magic(&db, &t1, &t2, "愿力强化", "愿力强化").unwrap();
    let evo_state = BattleState::new_with_magic(&db, &t1, &t2, &m1, &m2).unwrap();
    assert!(!base_state.teams[0].has_boss_bloodline);
    assert_eq!(base_state.teams[0].wish_uses_left, 2);
    assert!(evo_state.teams[0].has_boss_bloodline);
    assert_eq!(evo_state.teams[0].wish_uses_left, 0);
    assert!(evo_state.teams[0].pets[0].max_hp > base_state.teams[0].pets[0].max_hp);

    // Custom team WITHOUT boss-capable pet requesting 进化之力 must auto-downgrade to 愿力强化
    let non_boss_cfg = CustomMatchupConfig {
        p1_team: vec![TeamSlotSpec {
            pet_name: "卡瓦重".into(),
            nature: "淘气".into(),
            ivs: vec!["hp".into(), "def".into(), "mdef".into()],
            skills: vec!["水柱喷射".into()],
            bloodline: String::new(),
        }],
        p2_team: vec![],
        p1_magic: "进化之力".into(),
        p2_magic: "进化之力".into(),
    };
    let (nt1, nt2, nm1, nm2) = db.resolve_matchup(&non_boss_cfg, &mut rng);
    assert_eq!(nm1, "愿力强化", "Team without boss-capable pet must downgrade from 进化之力");
    assert_eq!(nm2, "进化之力", "Empty P2 requesting 进化之力 must auto-fill a boss-capable pet");
    assert!(SimDatabase::team_has_boss_capable_pet(&nt2));
    let nb_state = BattleState::new_with_magic(&db, &nt1, &nt2, &nm1, &nm2).unwrap();
    assert!(!nb_state.teams[0].has_boss_bloodline);
    assert_eq!(nb_state.teams[0].wish_uses_left, 2);
    assert!(nb_state.teams[1].has_boss_bloodline);
    assert_eq!(nb_state.teams[1].wish_uses_left, 0);

    // random_team_and_magic must yield both magics and guarantee boss-capable pet for 进化之力
    let mut seen_wish = 0usize;
    let mut seen_evo = 0usize;
    for _ in 0..40 {
        let (rt, mag) = db.random_team_and_magic(&mut rng, 6);
        assert_eq!(rt.len(), 6);
        for slot in &rt {
            let pid = db.pet_id(&slot.pet_name).unwrap();
            assert!(!SimDatabase::is_placeholder_stats(&db.pets[pid].base_stats));
            assert!(!SimDatabase::is_boss_evolved_form(&slot.pet_name));
        }
        if mag == "进化之力" {
            seen_evo += 1;
            assert!(SimDatabase::team_has_boss_capable_pet(&rt));
        } else {
            assert_eq!(mag, "愿力强化");
            seen_wish += 1;
        }
    }
    assert!(seen_wish > 0 && seen_evo > 0);
}

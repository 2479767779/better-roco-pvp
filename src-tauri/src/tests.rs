use crate::advisor::TacticalAdvisor;
use crate::damage::{
    calculate_damage, estimate_speed_range, estimate_stats, freeze_lethal_threshold,
    ivs_from_list, nature_multipliers, starfall_execute_damage,
};
use crate::knowledge::{resolve_project_root, KnowledgeBase};
use crate::memory::MatchMemory;
use crate::models::{
    AutoTeamSlot, BannerEvent, BattleScene, BattleState, RoiConfig, SkillSlotState, TeamPetBuild,
    UnitState,
};
use crate::replay::{list_replays, save_replay, MatchReplay, ReplayTurn};
use crate::sim_bridge::SimRuntime;
use crate::team::default_user_team;
use crate::vision::capture::load_image_rgb;
use crate::vision::ocr::{
    parse_hp_pair, parse_hp_percent, parse_speed_range, parse_speed_single,
};
use crate::vision::parser::{count_red_dots, detect_switch_menu_open, BattleScreenParser};

#[test]
fn test_s5_bwiki_db_loaded() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();

    assert!(kb.pets.len() >= 600, "expected >=600 pets, got {}", kb.pets.len());
    assert!(kb.skills.len() >= 600, "expected >=600 skills, got {}", kb.skills.len());
    assert!(
        kb.pet_learnsets.len() >= 300,
        "expected >=300 learnsets, got {}",
        kb.pet_learnsets.len()
    );
    assert!(
        kb.abilities.len() >= 150,
        "expected >=150 abilities, got {}",
        kb.abilities.len()
    );
    assert!(kb.marks.len() >= 10, "expected >=10 marks, got {}", kb.marks.len());

    // S5 BWIKI checks
    let ming = kb.get_pet("冥古龙").expect("冥古龙 missing");
    assert_eq!(ming.types, vec!["幽".to_string(), "龙".to_string()]);
    assert!(kb.get_pet("画间沉铁兽").is_some());
    assert!(kb.get_pet("克莱因龙").is_some());

    let yuyi = kb.get_skill("羽翼庇护").expect("羽翼庇护 missing");
    assert_eq!(yuyi.cost, 2);
    assert!(kb.get_skill("吓退").is_some());
    assert!(kb.get_skill("冥暗诅咒").is_some());
    assert!(kb.get_skill("严霜").is_some());

    let dimo_sets = kb.infer_enemy_sets("迪莫", &[]);
    assert!(!dimo_sets.is_empty(), "expected learnset fallback sets for 迪莫");
}

#[test]
fn test_type_chart_and_fuzzy_match() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();

    assert_eq!(kb.types.len(), 18);
    assert_eq!(kb.type_multiplier("光", &["幽".to_string()]), 2.0);
    assert_eq!(kb.type_multiplier("幽", &["光".to_string()]), 2.0);

    // Formula v3 additive weakness (3.0x max) & multiplicative resistance (0.25x min)
    assert_eq!(
        kb.type_multiplier("火", &["草".to_string(), "冰".to_string()]),
        3.0
    );
    assert_eq!(
        kb.type_multiplier("草", &["火".to_string(), "龙".to_string()]),
        0.25
    );

    // Official Water chart checks from tutorial
    assert_eq!(kb.type_multiplier("水", &["水".to_string()]), 1.0);
    assert_eq!(kb.type_multiplier("水", &["冰".to_string()]), 0.5);
    assert_eq!(kb.type_multiplier("水", &["火".to_string()]), 2.0);

    // 尖嘴狐仙 (火 + 冰) checks from tutorial
    assert_eq!(
        kb.type_multiplier("地", &["火".to_string(), "冰".to_string()]),
        3.0
    );
    assert_eq!(
        kb.type_multiplier("冰", &["火".to_string(), "冰".to_string()]),
        0.25
    );
    assert_eq!(
        kb.type_multiplier("水", &["火".to_string(), "冰".to_string()]),
        1.0
    );

    assert_eq!(kb.match_pet("鸭吉吉 ♂").as_deref(), Some("鸭吉吉"));
    assert_eq!(kb.match_pet("移吉吉").as_deref(), Some("鸭吉吉"));
    assert_eq!(kb.match_pet("鸭古吉").as_deref(), Some("鸭吉吉"));
    assert_eq!(kb.match_skill("羽翼底护").as_deref(), Some("羽翼庇护"));
    assert_eq!(kb.match_skill("音皮弹").as_deref(), Some("音波弹"));
}

#[test]
fn test_damage_and_starfall() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let duck = kb.get_pet("鸭吉吉").unwrap();
    let sound = kb.get_skill("音波弹").unwrap();

    let stats = estimate_stats(duck, 60, None, None, Some(403));
    assert_eq!(stats["hp"], 403);

    // OCR live_power already includes 1.25x STAB -> stab must be 1.0 (no double STAB)
    let dmg = calculate_damage(duck, duck, sound, Some(112), 60, &kb, &stats, &stats, Some(403))
        .unwrap();
    assert_eq!(dmg.stab, 1.0);
    assert_eq!(dmg.effective_power, 112);
    assert!(dmg.max_dmg >= dmg.min_dmg);

    // Raw DB power (live_power = None) applies 1.25x STAB
    let dmg_raw =
        calculate_damage(duck, duck, sound, None, 60, &kb, &stats, &stats, Some(403)).unwrap();
    assert_eq!(dmg_raw.stab, 1.25);

    // +20% / -10% 5-star PVP nature modifiers check
    let neutral_stats = estimate_stats(duck, 60, None, None, None);
    let timid_nat = nature_multipliers("胆小");
    let full_iv = ivs_from_list(&["hp".into(), "matk".into(), "spd".into()]);
    let timid_stats = estimate_stats(duck, 60, Some(&timid_nat), Some(&full_iv), None);
    assert!(
        timid_stats["spd"] as f64 > neutral_stats["spd"] as f64 * 1.15,
        "timid spd {} should exceed 1.15 * neutral {}",
        timid_stats["spd"],
        neutral_stats["spd"]
    );
    let (spd_low, spd_high) = estimate_speed_range(duck, 60);
    assert_eq!(spd_high, timid_stats["spd"]);
    assert!(spd_low < neutral_stats["spd"]);

    assert_eq!(starfall_execute_damage(1), 1);
    assert_eq!(starfall_execute_damage(10), 316);
    assert_eq!(freeze_lethal_threshold(400, 5), 100);
}

#[test]
fn test_team_switch_recommendations() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &root.join("data").join("models"),
    )
    .unwrap();
    let team = default_user_team();

    let state = BattleState {
        scene: BattleScene::BattleTurnReady,
        self_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        enemy_unit: UnitState {
            raw_name: "星光熠熠".into(),
            name: "星光熠熠".into(),
            level: 60,
            hp_current: None,
            hp_max: None,
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        self_skills: vec![SkillSlotState {
            slot: 1,
            raw_name: "音波弹".into(),
            name: "音波弹".into(),
            cost: Some(1),
            live_power: Some(112),
            raw_power: "112".into(),
        }],
        ..Default::default()
    };

    let (advice, _) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, Some(&team), None);
    assert_eq!(advice.switch_recommendations.len(), 5);
    // All 5 bench candidates should be scored and sorted descending
    assert!(
        advice.switch_recommendations[0].score >= advice.switch_recommendations[1].score,
        "switch recommendations not sorted: {:?}",
        advice.switch_recommendations
    );
}

#[test]
fn test_v05_payoff_matrix_and_defense_cd() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &root.join("data").join("models"),
    )
    .unwrap();

    let mut state = BattleState {
        scene: BattleScene::BattleTurnReady,
        self_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        enemy_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: None,
            hp_max: None,
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        self_skills: vec![
            SkillSlotState {
                slot: 1,
                raw_name: "音波弹".into(),
                name: "音波弹".into(),
                cost: Some(1),
                live_power: Some(112),
                raw_power: "112".into(),
            },
            SkillSlotState {
                slot: 2,
                raw_name: "听桥".into(),
                name: "听桥".into(),
                cost: Some(4),
                live_power: None,
                raw_power: "--".into(),
            },
            SkillSlotState {
                slot: 3,
                raw_name: "截拳".into(),
                name: "截拳".into(),
                cost: Some(3),
                live_power: Some(90),
                raw_power: "90".into(),
            },
        ],
        enemy_defense_on_cd: false,
        ..Default::default()
    };

    let (advice_no_cd, _) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, None, None);
    let sound_no_cd = advice_no_cd
        .skill_evaluations
        .iter()
        .find(|e| e.name == "音波弹")
        .unwrap();
    assert!(sound_no_cd.expected_ev.is_some());
    assert!(sound_no_cd.worst_case_score.is_some());

    // Now test memory defense-CD tracking after enemy casts a defense skill
    let mut mem = MatchMemory::default();
    let anim_def = BattleState {
        scene: BattleScene::BattleAnimation,
        banner_events: vec![BannerEvent {
            side: "enemy".into(),
            kind: "cast".into(),
            pet_name: "鸭吉吉".into(),
            skill_name: Some("羽翼庇护".into()),
            cost: Some(2),
            raw_text: "鸭吉吉使出了 ★2 羽翼庇护".into(),
            timestamp: "12:00:00".into(),
        }],
        ..Default::default()
    };
    mem.update_from_state(&anim_def, &kb);
    assert!(mem.enemy_defense_on_cd, "enemy defense should be on CD after 羽翼庇护");

    state.enemy_defense_on_cd = mem.enemy_defense_on_cd;
    let (advice_cd, _) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, None, None);
    let sound_cd = advice_cd
        .skill_evaluations
        .iter()
        .find(|e| e.name == "音波弹")
        .unwrap();
    assert!(
        sound_cd.score > sound_no_cd.score,
        "attack score with enemy defense on CD ({}) should exceed no-CD ({})",
        sound_cd.score,
        sound_no_cd.score
    );
    assert!(advice_cd
        .tactical_notes
        .iter()
        .any(|n| n.contains("防御 CD 空窗")));
}

#[test]
fn test_v05_replay_save_and_list() {
    let temp_root = std::env::temp_dir().join(format!(
        "better_roco_replay_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_root);

    let mut replay = MatchReplay::new();
    replay.match_id = "test_match_001".to_string();
    replay.outcome = "win".to_string();
    replay.self_team = vec!["鸭吉吉".into(), "迪莫".into()];
    replay.enemy_revealed_pets = vec!["星光熠熠".into()];
    replay.turns.push(ReplayTurn {
        turn_index: 1,
        timestamp: "12:00:05".into(),
        self_pet: "鸭吉吉".into(),
        self_hp_cur: Some(403),
        self_hp_max: Some(403),
        self_energy: Some(10),
        enemy_pet: "星光熠熠".into(),
        enemy_hp_pct: Some(100.0),
        enemy_energy: Some(10),
        enemy_defense_on_cd: false,
        self_skills: vec!["音波弹".into()],
        recommended_action: "首推 [1] 音波弹".into(),
        observed_events: vec![],
    });

    let saved = save_replay(&temp_root, &replay).unwrap();
    assert!(std::path::Path::new(&saved).exists());

    let listed = list_replays(&temp_root);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].match_id, "test_match_001");
    assert_eq!(listed[0].turn_count, 1);
    assert_eq!(listed[0].outcome, "win");

    let _ = std::fs::remove_dir_all(&temp_root);
}

#[test]
fn test_vision_end_to_end_sample_duck() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &root.join("data").join("models"),
    )
    .unwrap();
    let img = load_image_rgb(&root.join("samples").join("pvp_sample_duck.jpg")).unwrap();

    let state = parser.parse(&img, &kb);
    assert_eq!(state.scene, BattleScene::BattleTurnReady);
    assert_eq!(state.self_unit.name, "鸭吉吉");
    assert_eq!(state.self_unit.level, 60);
    assert_eq!(state.self_unit.hp_current, Some(403));
    assert_eq!(state.self_unit.hp_max, Some(403));
    assert_eq!(state.self_unit.energy, Some(10));

    assert_eq!(state.enemy_unit.name, "鸭吉吉");
    assert_eq!(state.enemy_unit.level, 60);
    assert_eq!(state.enemy_unit.hp_percent, Some(100.0));
    assert_eq!(state.enemy_unit.energy, Some(10));

    let s1 = state.self_skills.iter().find(|s| s.slot == 1).unwrap();
    let s2 = state.self_skills.iter().find(|s| s.slot == 2).unwrap();
    let s3 = state.self_skills.iter().find(|s| s.slot == 3).unwrap();
    let s4 = state.self_skills.iter().find(|s| s.slot == 4).unwrap();

    assert_eq!(s1.name, "音波弹");
    assert_eq!(s1.cost, Some(1));
    assert_eq!(s1.live_power, Some(112));
    assert_eq!(s2.name, "热身运动");
    assert_eq!(s2.cost, Some(2));
    assert_eq!(s3.name, "羽翼庇护");
    assert_eq!(s3.cost, Some(2));
    assert_eq!(s4.name, "快速移动");
    assert_eq!(s4.cost, Some(1));

    let team = default_user_team();
    let (advice, badges) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, Some(&team), None);
    assert_eq!(advice.skill_evaluations.len(), 4);
    assert_eq!(advice.switch_recommendations.len(), 5);
    assert!(!badges.is_empty());
}

#[test]
fn test_multi_scene_video_frames() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &root.join("data").join("models"),
    )
    .unwrap();
    let scenes_dir = root.join("samples").join("scenes");
    let team = default_user_team();

    // 1. Overworld / post-match -> Overworld & empty HUD badges
    let lobby = load_image_rgb(&scenes_dir.join("lobby_overworld.jpg")).unwrap();
    let s_lobby = parser.parse(&lobby, &kb);
    assert_eq!(s_lobby.scene, BattleScene::Overworld);
    let (_, lobby_badges) = TacticalAdvisor::analyze(&kb, &s_lobby, &parser.rois, Some(&team), None);
    assert!(lobby_badges.is_empty());

    // 2. LeadSelection -> scans 6-pet roster + HP
    let lead = load_image_rgb(&scenes_dir.join("lead_select.jpg")).unwrap();
    let s_lead = parser.parse(&lead, &kb);
    println!("LeadSelection pets: {:?}", s_lead.auto_team_pets);
    println!("LeadSelection slots: {:?}", s_lead.auto_team_slots);
    assert_eq!(s_lead.scene, BattleScene::LeadSelection);
    assert!(
        s_lead.auto_team_pets.len() >= 4,
        "got {:?}",
        s_lead.auto_team_pets
    );
    assert!(s_lead.auto_team_pets.iter().any(|p| p == "龙息帕尔"));
    assert!(s_lead.auto_team_pets.iter().any(|p| p == "伊兰亚龙"));
    let hp_hits = s_lead
        .auto_team_slots
        .iter()
        .filter(|s| s.hp_max.is_some())
        .count();
    assert!(
        hp_hits >= 4,
        "expected >=4 lead HP OCR hits, got {}: {:?}",
        hp_hits,
        s_lead.auto_team_slots
    );

    // 3. Enemy cast banner -> catches 吓退
    let cast = load_image_rgb(&scenes_dir.join("enemy_cast_banner.jpg")).unwrap();
    let s_cast = parser.parse(&cast, &kb);
    println!("Cast banner events: {:?}", s_cast.banner_events);
    assert_eq!(s_cast.scene, BattleScene::BattleAnimation);
    assert!(
        s_cast
            .banner_events
            .iter()
            .any(|e| e.side == "enemy" && e.kind == "cast" && e.skill_name.as_deref() == Some("吓退")),
        "missing enemy cast 吓退: {:?}",
        s_cast.banner_events
    );

    // 4. Enemy summon banner -> catches 克莱因龙
    let summon = load_image_rgb(&scenes_dir.join("enemy_summon_banner.jpg")).unwrap();
    let s_summon = parser.parse(&summon, &kb);
    println!("Summon banner events: {:?}", s_summon.banner_events);
    assert_eq!(s_summon.scene, BattleScene::BattleAnimation);
    assert!(
        s_summon
            .banner_events
            .iter()
            .any(|e| e.side == "enemy" && e.kind == "summon" && e.pet_name == "克莱因龙"),
        "missing enemy summon 克莱因龙: {:?}",
        s_summon.banner_events
    );

    // 5. Turn ready frame at 1280x720
    let turn = load_image_rgb(&scenes_dir.join("turn_ready.jpg")).unwrap();
    let s_turn = parser.parse(&turn, &kb);
    assert_eq!(s_turn.scene, BattleScene::BattleTurnReady);
    assert_eq!(s_turn.self_unit.name, "鸭吉吉");
}

#[test]
fn test_v06_sim_bridge_kill_line_and_random_team() {
    let root = resolve_project_root();
    let data_dir = root.join("data");
    let kb = KnowledgeBase::load_from_dir(&data_dir).unwrap();
    let sim = SimRuntime::load(&data_dir).expect("SimRuntime should load DB + PPO net");
    assert!(sim.net.is_some(), "expected pvp_policy_value.json to load");

    let rois: RoiConfig = serde_json::from_str(
        &std::fs::read_to_string(root.join("config").join("rois_16_9.json")).unwrap(),
    )
    .unwrap();

    let saved_team = default_user_team();
    let mut mem = MatchMemory::default();

    // Simulate LeadSelection with random pets not in default_user_team
    let lead_state = BattleState {
        scene: BattleScene::LeadSelection,
        auto_team_pets: vec!["鸭吉吉".into(), "龙息帕尔".into(), "古卷执政官".into()],
        auto_team_slots: vec![
            AutoTeamSlot {
                pet_name: "鸭吉吉".into(),
                hp_max: Some(403),
                inferred_hp_iv: Some(true),
            },
            AutoTeamSlot {
                pet_name: "龙息帕尔".into(),
                hp_max: Some(442),
                inferred_hp_iv: Some(true),
            },
            AutoTeamSlot {
                pet_name: "古卷执政官".into(),
                hp_max: Some(410),
                inferred_hp_iv: Some(true),
            },
        ],
        ..Default::default()
    };
    mem.update_from_state(&lead_state, &kb);

    let turn_state = BattleState {
        scene: BattleScene::BattleTurnReady,
        self_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        enemy_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: None,
            hp_max: None,
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        self_skills: vec![
            SkillSlotState {
                slot: 1,
                raw_name: "音波弹".into(),
                name: "音波弹".into(),
                cost: Some(1),
                live_power: Some(112),
                raw_power: "112".into(),
            },
            SkillSlotState {
                slot: 2,
                raw_name: "羽翼庇护".into(),
                name: "羽翼庇护".into(),
                cost: Some(2),
                live_power: None,
                raw_power: "--".into(),
            },
        ],
        ..Default::default()
    };
    mem.update_from_state(&turn_state, &kb);

    // Non-destructive live override
    mem.set_live_override(TeamPetBuild {
        pet_name: "龙息帕尔".into(),
        nature: "固执（+物攻 -魔攻）".into(),
        ivs: vec!["hp".into(), "atk".into(), "spd".into()],
        skills: vec![],
        bloodline: "".into(),
        is_boss_form: false,
        hp_max_override: None,
        exact_speed: None,
    });

    let (eff_team, is_random) = mem.effective_team(&saved_team, &kb);
    assert!(is_random, "expected random team mode when non-preset pets scanned");
    assert_eq!(eff_team.slots.len(), 3);
    assert_eq!(eff_team.slots[1].nature, "固执（+物攻 -魔攻）");
    assert!(eff_team.slots[0].skills.contains(&"音波弹".to_string()));
    // Saved fixed preset remains completely untouched
    assert_eq!(saved_team.slots[1].pet_name, "贝古斯");

    let (advice, badges) =
        TacticalAdvisor::analyze(&kb, &turn_state, &rois, Some(&eff_team), Some(&sim));

    let sim_advice = advice.sim_advice.expect("sim_advice missing");
    assert!((0.0..=100.0).contains(&sim_advice.winrate_pct));
    assert!(!sim_advice.top_actions.is_empty());

    let kl = advice.kill_line.expect("kill_line missing");
    assert!(kl.enemy_phys_power_needed > 0 && kl.enemy_magic_power_needed > 0);

    let wish = advice.wish_impact.expect("wish_impact missing");
    assert!(wish.counter_max_pct > wish.base_max_pct * 2.2);

    assert!(!advice.enemy_counter_pool.is_empty());
    assert!(badges.iter().any(|b| b.title.contains("胜率")));
}

#[test]
fn test_v07_speed_compare_and_faint_handling() {
    let root = resolve_project_root();
    let data_dir = root.join("data");
    let kb = KnowledgeBase::load_from_dir(&data_dir).unwrap();
    let sim = SimRuntime::load(&data_dir).expect("SimRuntime should load DB + PPO net");
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &data_dir.join("models"),
    )
    .unwrap();

    // 1. OCR helper edge cases: 0/403, single-digit 5/352, 0%, exact speed & speed range
    assert_eq!(parse_hp_pair("0/403"), (Some(0), Some(403)));
    assert_eq!(parse_hp_pair("5/352"), (Some(5), Some(352)));
    assert_eq!(parse_hp_percent("0%"), Some(0.0));
    assert_eq!(parse_hp_percent("O%"), Some(0.0));
    assert_eq!(parse_speed_single("速度 234"), Some(234));
    assert_eq!(parse_speed_range("速度 154~228"), Some((154, 228)));

    // 2. Red-dot faint counter & switch-menu detector must have zero false positives on normal turn screenshots
    let duck_img = load_image_rgb(&root.join("samples").join("pvp_sample_duck.jpg")).unwrap();
    assert_eq!(
        count_red_dots(&duck_img, parser.rois.self_team_dots.box_coords),
        0
    );
    assert_eq!(
        count_red_dots(&duck_img, parser.rois.enemy_team_dots.box_coords),
        0
    );
    assert!(!detect_switch_menu_open(
        &duck_img,
        parser.rois.btn_switch.box_coords,
        parser.rois.btn_skill.box_coords
    ));

    let turn_img = load_image_rgb(&root.join("samples").join("scenes").join("turn_ready.jpg")).unwrap();
    assert_eq!(
        count_red_dots(&turn_img, parser.rois.self_team_dots.box_coords),
        0
    );
    assert_eq!(
        count_red_dots(&turn_img, parser.rois.enemy_team_dots.box_coords),
        0
    );
    assert!(!detect_switch_menu_open(
        &turn_img,
        parser.rois.btn_switch.box_coords,
        parser.rois.btn_skill.box_coords
    ));

    // 3. SpeedCompare caching in MatchMemory -> TacticalAdvisor uses exact speed
    let mut mem = MatchMemory::default();
    let saved_team = default_user_team();
    mem.update_from_state(
        &BattleState {
            scene: BattleScene::LeadSelection,
            auto_team_pets: vec![
                "鸭吉吉".into(),
                "翼龙".into(),
                "古卷执政官".into(),
            ],
            ..Default::default()
        },
        &kb,
    );

    let speed_frame = BattleState {
        scene: BattleScene::BattleAnimation,
        self_unit: UnitState {
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            energy: Some(10),
            ..Default::default()
        },
        enemy_unit: UnitState {
            name: "影子剪纸".into(),
            level: 60,
            hp_percent: Some(100.0),
            energy: Some(10),
            ..Default::default()
        },
        speed_compare: Some(crate::models::SpeedCompareReading {
            self_speed: Some(234),
            enemy_speed_range: Some((154, 228)),
            self_speed_trend: Some("up".into()),
            raw_self: "速度 234".into(),
            raw_enemy: "速度 154~228".into(),
        }),
        ..Default::default()
    };
    mem.update_from_state(&speed_frame, &kb);
    assert_eq!(mem.self_exact_speed_by_pet.get("鸭吉吉").copied(), Some(234));
    assert_eq!(
        mem.enemy_exact_speed_range_by_pet.get("影子剪纸").copied(),
        Some((154, 228))
    );

    let (eff_team, _) = mem.effective_team(&saved_team, &kb);
    assert_eq!(eff_team.slots[0].exact_speed, Some(234));

    let turn_after_popup = BattleState {
        scene: BattleScene::BattleTurnReady,
        self_unit: UnitState {
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            energy: Some(10),
            ..Default::default()
        },
        enemy_unit: UnitState {
            name: "影子剪纸".into(),
            level: 60,
            hp_percent: Some(84.0),
            energy: Some(8),
            ..Default::default()
        },
        self_exact_speed: Some(234),
        enemy_exact_speed_range: Some((154, 228)),
        self_skills: vec![SkillSlotState {
            slot: 1,
            raw_name: "音波弹".into(),
            name: "音波弹".into(),
            cost: Some(1),
            live_power: Some(112),
            raw_power: "112".into(),
        }],
        ..Default::default()
    };
    let (advice_spd, _) =
        TacticalAdvisor::analyze(&kb, &turn_after_popup, &parser.rois, Some(&eff_team), Some(&sim));
    assert!(
        advice_spd.speed_comparison.contains("⚡实测稳先手")
            && advice_spd.speed_comparison.contains("234")
            && advice_spd.speed_comparison.contains("154~228"),
        "unexpected speed_comparison: {}",
        advice_spd.speed_comparison
    );

    // 4. Mid-battle attach should NOT falsely mark active alive pet as fainted even if red dots > 0
    let mut mid_mem = MatchMemory::default();
    mid_mem.update_from_state(
        &BattleState {
            scene: BattleScene::BattleTurnReady,
            self_unit: UnitState {
                name: "翼龙".into(),
                level: 60,
                hp_current: Some(215),
                hp_max: Some(352),
                energy: Some(6),
                ..Default::default()
            },
            enemy_unit: UnitState {
                name: "影子剪纸".into(),
                level: 60,
                hp_percent: Some(84.0),
                energy: Some(6),
                ..Default::default()
            },
            self_fainted_count: 1,
            enemy_fainted_count: 1,
            ..Default::default()
        },
        &kb,
    );
    assert!(mid_mem.self_fainted_pets.is_empty());
    assert!(mid_mem.enemy_fainted_pets.is_empty());

    // Transition bump + pet swap catches skipped 0 HP frame; direct 0 HP catches self/enemy faint; revive unmarks
    mid_mem.update_from_state(
        &BattleState {
            scene: BattleScene::BattleTurnReady,
            self_unit: UnitState {
                name: "古卷执政官".into(),
                level: 60,
                hp_current: Some(410),
                hp_max: Some(410),
                energy: Some(6),
                ..Default::default()
            },
            enemy_unit: UnitState {
                name: "影子剪纸".into(),
                level: 60,
                hp_percent: Some(0.0),
                energy: Some(6),
                ..Default::default()
            },
            self_fainted_count: 2,
            enemy_fainted_count: 2,
            ..Default::default()
        },
        &kb,
    );
    assert!(mid_mem.self_fainted_pets.contains(&"翼龙".to_string()));
    assert!(mid_mem.enemy_fainted_pets.contains(&"影子剪纸".to_string()));

    // Revive self-heal removes pet from fainted list
    mid_mem.update_from_state(
        &BattleState {
            scene: BattleScene::BattleTurnReady,
            self_unit: UnitState {
                name: "翼龙".into(),
                level: 60,
                hp_current: Some(180),
                hp_max: Some(352),
                ..Default::default()
            },
            self_fainted_count: 1,
            ..Default::default()
        },
        &kb,
    );
    assert!(!mid_mem.self_fainted_pets.contains(&"翼龙".to_string()));

    // 5. EnemyFainted suppresses skill suggestions & skill badges
    let enemy_fainted_state = BattleState {
        scene: BattleScene::EnemyFainted,
        self_unit: UnitState {
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            energy: Some(6),
            ..Default::default()
        },
        enemy_unit: UnitState {
            name: "阿瓦鲨".into(),
            level: 60,
            hp_percent: Some(0.0),
            energy: Some(6),
            ..Default::default()
        },
        enemy_fainted_count: 2,
        enemy_fainted_pets: vec!["阿瓦鲨".into()],
        enemy_revealed_pets: vec!["阿瓦鲨".into(), "影子剪纸".into()],
        ..Default::default()
    };
    let (advice_ef, badges_ef) =
        TacticalAdvisor::analyze(&kb, &enemy_fainted_state, &parser.rois, Some(&eff_team), Some(&sim));
    assert!(advice_ef.skill_evaluations.is_empty());
    assert!(advice_ef.summary.contains("已阵亡"));
    assert!(badges_ef.iter().all(|b| b.kind != "skill"));

    // 6. ForcedSwitch & SwitchMenu exclude fainted pets from switch_recommendations and sim actions
    let forced_state = BattleState {
        scene: BattleScene::ForcedSwitch,
        self_unit: UnitState {
            name: "翼龙".into(),
            level: 60,
            hp_current: Some(0),
            hp_max: Some(352),
            energy: Some(6),
            ..Default::default()
        },
        enemy_unit: UnitState {
            name: "影子剪纸".into(),
            level: 60,
            hp_percent: Some(84.0),
            energy: Some(6),
            ..Default::default()
        },
        self_fainted_count: 2,
        enemy_fainted_count: 2,
        self_fainted_pets: vec!["鸭吉吉".into(), "翼龙".into()],
        ..Default::default()
    };
    let (advice_fs, badges_fs) =
        TacticalAdvisor::analyze(&kb, &forced_state, &parser.rois, Some(&eff_team), Some(&sim));
    assert!(advice_fs.skill_evaluations.is_empty());
    assert!(badges_fs.iter().all(|b| b.kind != "skill"));
    assert!(
        advice_fs
            .switch_recommendations
            .iter()
            .all(|s| s.pet_name != "鸭吉吉" && s.pet_name != "翼龙"),
        "fainted pets leaked into switch recommendations: {:?}",
        advice_fs.switch_recommendations
    );
    assert!(advice_fs
        .switch_recommendations
        .iter()
        .any(|s| s.pet_name == "古卷执政官"));

    let sim_fs = advice_fs
        .sim_advice
        .expect("SimRuntime should run in ForcedSwitch");
    assert!(
        sim_fs
            .top_actions
            .iter()
            .all(|a| a.action_kind == "switch" && !a.label.contains("鸭吉吉") && !a.label.contains("翼龙")),
        "unexpected forced-switch sim actions: {:?}",
        sim_fs.top_actions
    );

    // Optional local-only verification when caller supplies real screenshots via env vars
    if let Ok(p1) = std::env::var("ROCO_VERIFY_SHOT1") {
        let img1 = load_image_rgb(std::path::Path::new(&p1)).unwrap();
        let st1 = parser.parse(&img1, &kb);
        let sc1 = st1
            .speed_compare
            .as_ref()
            .expect("shot1 should parse speed_compare popup");
        assert_eq!(sc1.self_speed, Some(234), "shot1 self_speed mismatch: {sc1:?}");
        assert_eq!(
            sc1.enemy_speed_range,
            Some((154, 228)),
            "shot1 enemy_speed_range mismatch: {sc1:?}"
        );
        assert_eq!(st1.enemy_fainted_count, 2, "shot1 enemy_fainted_count");
        assert!(st1.self_skills.is_empty(), "shot1 self_skills should be empty");
    }
    if let Ok(p2) = std::env::var("ROCO_VERIFY_SHOT2") {
        let img2 = load_image_rgb(std::path::Path::new(&p2)).unwrap();
        let st2 = parser.parse(&img2, &kb);
        assert_eq!(st2.scene, BattleScene::SwitchMenu, "shot2 scene");
        assert_eq!(st2.self_fainted_count, 2, "shot2 self_fainted_count");
        assert_eq!(st2.enemy_fainted_count, 2, "shot2 enemy_fainted_count");
    }
}

#[test]
fn test_v08_roi_cache_and_hud_stability_gate() {
    use crate::vision::stability::FrameStabilityGate;
    use std::time::Instant;

    let root = resolve_project_root();
    let data_dir = root.join("data");
    let kb = KnowledgeBase::load_from_dir(&data_dir).unwrap();
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &data_dir.join("models"),
    )
    .unwrap();

    let duck_img = load_image_rgb(&root.join("samples").join("pvp_sample_duck.jpg")).unwrap();

    // 1. Zero-copy stability gate catches tiny local HUD edits (<1% screen) while skipping identical frames
    let mut gate = FrameStabilityGate::new(1.8);
    assert!(gate.should_process(&duck_img), "first frame must pass");
    assert!(!gate.should_process(&duck_img), "identical frame must be skipped");

    let mut hud_edited = duck_img.clone();
    let w = hud_edited.width();
    let h = hud_edited.height();
    // Flip a small patch inside the top-right enemy HUD (x=0.86..0.95, y=0.05..0.10)
    for y in ((h as f32 * 0.05) as u32)..((h as f32 * 0.10) as u32) {
        for x in ((w as f32 * 0.86) as u32)..((w as f32 * 0.95) as u32) {
            hud_edited.put_pixel(x, y, image::Rgb([255, 40, 40]));
        }
    }
    assert!(
        gate.should_process(&hud_edited),
        "small local HUD change must trigger stability gate"
    );

    // 2. Per-ROI dirty cache speeds up repeated frame parsing with identical output
    parser.clear_cache();
    let t0 = Instant::now();
    let st_cold = parser.parse(&duck_img, &kb);
    let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let st_warm = parser.parse(&duck_img, &kb);
    let warm_ms = t1.elapsed().as_secs_f64() * 1000.0;

    println!(
        "v0.8 parser timing on {}x{}: cold={:.2} ms, warm_cache={:.2} ms",
        duck_img.width(),
        duck_img.height(),
        cold_ms,
        warm_ms
    );

    assert_eq!(st_cold.scene, st_warm.scene);
    assert_eq!(st_cold.self_unit.name, st_warm.self_unit.name);
    assert_eq!(st_cold.self_unit.hp_current, st_warm.self_unit.hp_current);
    assert_eq!(st_cold.enemy_unit.name, st_warm.enemy_unit.name);
    assert_eq!(st_cold.self_skills.len(), st_warm.self_skills.len());
    for (a, b) in st_cold.self_skills.iter().zip(st_warm.self_skills.iter()) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.cost, b.cost);
        assert_eq!(a.live_power, b.live_power);
    }
    assert!(
        warm_ms < cold_ms,
        "expected warm cache ({warm_ms:.2} ms) to be faster than cold pass ({cold_ms:.2} ms)"
    );
}

#[test]
fn test_s5_meta_teams_valid_in_kb() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let teams = crate::load_meta_teams(&root);
    assert!(teams.len() >= 5, "expected >= 5 S5 meta teams, got {}", teams.len());

    for t in &teams {
        assert_eq!(t.slots.len(), 6, "team {} should have 6 slots", t.name);
        for slot in &t.slots {
            assert!(
                kb.get_pet(&slot.pet_name).is_some(),
                "meta pet {} in team {} missing from KnowledgeBase",
                slot.pet_name,
                t.name
            );
            assert!(
                slot.ivs.len() <= 3,
                "meta pet {} has >3 IVs: {:?}",
                slot.pet_name,
                slot.ivs
            );
            assert!(
                !slot.skills.is_empty(),
                "meta pet {} should list recommended skills",
                slot.pet_name
            );
        }
    }
}

#[test]
fn test_sim_bridge_evolution_power_and_boss_form() {
    let root = resolve_project_root();
    let data_dir = root.join("data");
    let kb = KnowledgeBase::load_from_dir(&data_dir).unwrap();
    let sim = SimRuntime::load(&data_dir).expect("SimRuntime should load DB + PPO net");
    let rois: RoiConfig = serde_json::from_str(
        &std::fs::read_to_string(root.join("config").join("rois_16_9.json")).unwrap(),
    )
    .unwrap();

    let mut evo_team = default_user_team();
    if let Some(slot) = evo_team.slots.iter_mut().find(|s| s.pet_name == "鸭吉吉") {
        slot.is_boss_form = true;
    }

    let state = BattleState {
        scene: BattleScene::BattleTurnReady,
        self_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: Some(403),
            hp_max: Some(403),
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        enemy_unit: UnitState {
            raw_name: "鸭吉吉".into(),
            name: "鸭吉吉".into(),
            level: 60,
            hp_current: None,
            hp_max: None,
            hp_percent: Some(100.0),
            energy: Some(10),
            energy_max: Some(10),
        },
        self_skills: vec![SkillSlotState {
            slot: 1,
            raw_name: "音波弹".into(),
            name: "音波弹".into(),
            cost: Some(1),
            live_power: Some(112),
            raw_power: "112".into(),
        }],
        ..Default::default()
    };

    let (advice, _) = TacticalAdvisor::analyze(&kb, &state, &rois, Some(&evo_team), Some(&sim));
    assert!(advice.wish_impact.is_none(), "进化之力队伍不应显示愿力冲击预览");
    let sim_advice = advice.sim_advice.expect("sim_advice missing");
    assert!(sim_advice.engine_label.contains("进化之力"));
    assert!(
        sim_advice.top_actions.iter().all(|a| a.action_kind != "wish"),
        "进化之力队伍不应推荐愿力冲击: {:?}",
        sim_advice.top_actions
    );

    // Non-boss pet with is_boss_form=true must safely fall back to 愿力强化
    let mut non_boss_team = default_user_team();
    for s in &mut non_boss_team.slots {
        s.is_boss_form = s.pet_name == "卡瓦重";
    }
    let (fb_advice, _) = TacticalAdvisor::analyze(&kb, &state, &rois, Some(&non_boss_team), Some(&sim));
    assert!(fb_advice.wish_impact.is_some(), "非首领宠应安全回退为愿力强化");
}

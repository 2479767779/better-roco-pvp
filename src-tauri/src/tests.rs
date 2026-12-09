use crate::advisor::TacticalAdvisor;
use crate::damage::{calculate_damage, estimate_stats, starfall_execute_damage};
use crate::knowledge::{resolve_project_root, KnowledgeBase};
use crate::models::{BattleState, SkillSlotState, UnitState};
use crate::team::default_user_team;
use crate::vision::capture::load_image_rgb;
use crate::vision::parser::BattleScreenParser;

#[test]
fn test_full_sqlite_db_loaded() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();

    assert!(kb.pets.len() >= 400, "expected >=400 pets, got {}", kb.pets.len());
    assert!(kb.skills.len() >= 450, "expected >=450 skills, got {}", kb.skills.len());
    assert!(kb.pet_learnsets.len() >= 300, "expected >=300 learnsets, got {}", kb.pet_learnsets.len());
    assert!(kb.abilities.len() >= 150, "expected >=150 abilities, got {}", kb.abilities.len());
    assert!(kb.marks.len() >= 10, "expected >=10 marks, got {}", kb.marks.len());

    // Curated pet & learnset fallback check on a pet NOT in meta_sets.json (e.g., 迪莫)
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
    assert_eq!(
        kb.type_multiplier("火", &["草".to_string(), "冰".to_string()]),
        4.0
    );
    assert_eq!(
        kb.type_multiplier("草", &["火".to_string(), "龙".to_string()]),
        0.25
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

    let dmg = calculate_damage(duck, duck, sound, Some(112), 60, &kb, &stats, &stats, Some(403))
        .unwrap();
    assert_eq!(dmg.stab, 1.25);
    assert_eq!(dmg.effective_power, 112);
    assert!(dmg.max_dmg > dmg.min_dmg);

    assert_eq!(starfall_execute_damage(1), 1);
    assert_eq!(starfall_execute_damage(10), 316);
}

#[test]
fn test_team_switch_recommendations() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser =
        BattleScreenParser::load(&root.join("config").join("rois_16_9.json"), &root.join("data").join("models"))
            .unwrap();
    let team = default_user_team();

    // 鸭吉吉 (翼/普通) facing 星光熠熠 (电/光, 2x vs 翼)
    let state = BattleState {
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

    let (advice, _) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, Some(&team));
    assert_eq!(advice.switch_recommendations.len(), 5);
    // 贝古斯 (地/机械) resists 电 & hits 电 2x with 地
    assert_eq!(advice.switch_recommendations[0].pet_name, "贝古斯");
}

#[test]
fn test_vision_end_to_end_sample_duck() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data")).unwrap();
    let parser =
        BattleScreenParser::load(&root.join("config").join("rois_16_9.json"), &root.join("data").join("models"))
            .unwrap();
    let img = load_image_rgb(&root.join("samples").join("pvp_sample_duck.jpg")).unwrap();

    let state = parser.parse(&img, &kb);
    println!("Parsed BattleState (467 pets DB): {:#?}", state);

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
    assert_eq!(s2.live_power, None);

    assert_eq!(s3.name, "羽翼庇护");
    assert_eq!(s3.cost, Some(2));
    assert_eq!(s3.live_power, None);

    assert_eq!(s4.name, "快速移动");
    assert_eq!(s4.cost, Some(1));
    assert_eq!(s4.live_power, None);

    let team = default_user_team();
    let (advice, badges) = TacticalAdvisor::analyze(&kb, &state, &parser.rois, Some(&team));
    assert_eq!(advice.skill_evaluations.len(), 4);
    assert_eq!(advice.switch_recommendations.len(), 5);
    assert!(!badges.is_empty());
}

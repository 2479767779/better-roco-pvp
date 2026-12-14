use crate::models::{TeamPetBuild, UserTeamConfig};
use std::fs;
use std::path::{Path, PathBuf};

pub fn default_user_team() -> UserTeamConfig {
    UserTeamConfig {
        team_name: "默认天梯主力队".to_string(),
        slots: vec![
            TeamPetBuild {
                pet_name: "鸭吉吉".to_string(),
                nature: "胆小（+速度 -物攻）".to_string(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec!["音波弹".into(), "热身运动".into(), "羽翼庇护".into(), "快速移动".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
            TeamPetBuild {
                pet_name: "贝古斯".to_string(),
                nature: "淘气（+物防 -魔攻）".to_string(),
                ivs: vec!["hp".into(), "def".into(), "atk".into()],
                skills: vec!["固守反击".into(), "当头棒喝".into(), "怨念".into(), "热身运动".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
            TeamPetBuild {
                pet_name: "星光熠熠".to_string(),
                nature: "胆小（+速度 -物攻）".to_string(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec!["雷暴".into(), "快速移动".into(), "羽翼庇护".into(), "星陨降临".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
            TeamPetBuild {
                pet_name: "恶魔狼".to_string(),
                nature: "爽朗（+速度 -魔攻）".to_string(),
                ivs: vec!["hp".into(), "atk".into(), "spd".into()],
                skills: vec!["暗影突袭".into(), "冰霜利爪".into(), "快速移动".into(), "当头棒喝".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
            TeamPetBuild {
                pet_name: "卡瓦重".to_string(),
                nature: "淘气（+物防 -魔攻）".to_string(),
                ivs: vec!["hp".into(), "def".into(), "mdef".into()],
                skills: vec!["速冻印记".into(), "水柱喷射".into(), "固守反击".into(), "冰霜利爪".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
            TeamPetBuild {
                pet_name: "烈火战神".to_string(),
                nature: "保守（+魔攻 -物攻）".to_string(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec!["爆裂火球".into(), "炽热冲锋".into(), "热身运动".into(), "固守反击".into()],
                bloodline: "".into(),
                is_boss_form: false,
                hp_max_override: None,
                exact_speed: None,
            },
        ],
    }
}

pub fn user_team_path(project_root: &Path) -> PathBuf {
    project_root.join("data").join("user_team.json")
}

pub fn load_user_team(project_root: &Path) -> UserTeamConfig {
    let path = user_team_path(project_root);
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<UserTeamConfig>(&raw) {
            if !parsed.slots.is_empty() {
                return parsed;
            }
        }
    }
    default_user_team()
}

pub fn save_user_team(project_root: &Path, team: &UserTeamConfig) -> Result<(), String> {
    let path = user_team_path(project_root);
    let content = serde_json::to_string_pretty(team)
        .map_err(|e| format!("Failed to serialize team config: {e}"))?;
    fs::write(&path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

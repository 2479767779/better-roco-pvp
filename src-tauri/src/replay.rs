use crate::models::BannerEvent;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplayTurn {
    pub turn_index: usize,
    pub timestamp: String,
    pub self_pet: String,
    pub self_hp_cur: Option<i32>,
    pub self_hp_max: Option<i32>,
    pub self_energy: Option<i32>,
    pub enemy_pet: String,
    pub enemy_hp_pct: Option<f64>,
    pub enemy_energy: Option<i32>,
    pub enemy_defense_on_cd: bool,
    pub self_skills: Vec<String>,
    pub recommended_action: String,
    pub observed_events: Vec<BannerEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchReplay {
    pub match_id: String,
    pub started_at: String,
    pub self_team: Vec<String>,
    pub enemy_revealed_pets: Vec<String>,
    pub enemy_skills_by_pet: HashMap<String, Vec<String>>,
    pub turns: Vec<ReplayTurn>,
    pub outcome: String,
    pub source: String,
}

impl Default for MatchReplay {
    fn default() -> Self {
        Self::new()
    }
}

impl MatchReplay {
    pub fn new() -> Self {
        let now = chrono::Local::now();
        Self {
            match_id: format!("match_{}", now.format("%Y%m%d_%H%M%S")),
            started_at: now.format("%Y-%m-%d %H:%M:%S").to_string(),
            self_team: Vec::new(),
            enemy_revealed_pets: Vec::new(),
            enemy_skills_by_pet: HashMap::new(),
            turns: Vec::new(),
            outcome: "undecided".to_string(),
            source: "better-roco-pvp".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaySummary {
    pub match_id: String,
    pub filename: String,
    pub started_at: String,
    pub turn_count: usize,
    pub outcome: String,
    pub self_team: Vec<String>,
    pub enemy_revealed_pets: Vec<String>,
}

pub fn save_replay(project_root: &Path, replay: &MatchReplay) -> Result<String, String> {
    let dir = project_root.join("data").join("replays");
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create replays dir: {e}"))?;

    let safe_id: String = replay
        .match_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let filename = format!("{safe_id}.json");
    let path = dir.join(&filename);

    let json = serde_json::to_string_pretty(replay)
        .map_err(|e| format!("Failed to serialize replay: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path.to_string_lossy().to_string())
}

pub fn list_replays(project_root: &Path) -> Vec<ReplaySummary> {
    let dir = project_root.join("data").join("replays");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(replay) = serde_json::from_str::<MatchReplay>(&content) else {
            continue;
        };
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        out.push(ReplaySummary {
            match_id: replay.match_id,
            filename,
            started_at: replay.started_at,
            turn_count: replay.turns.len(),
            outcome: replay.outcome,
            self_team: replay.self_team,
            enemy_revealed_pets: replay.enemy_revealed_pets,
        });
    }
    out.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    out
}

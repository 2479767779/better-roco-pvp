use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PetData {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub types: Vec<String>,
    pub base_stats: HashMap<String, i32>,
    #[serde(default)]
    pub traits: Vec<String>,
    #[serde(default)]
    pub evo_chain: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillData {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(rename = "type")]
    pub skill_type: String,
    pub category: String,
    pub cost: i32,
    pub power: Option<i32>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default = "default_hits")]
    pub hits: i32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub effect_summary: String,
}

fn default_hits() -> i32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbilityData {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkData {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaSetEntry {
    pub set_name: String,
    pub popularity: f64,
    #[serde(default)]
    pub nature: String,
    #[serde(default)]
    pub ivs: HashMap<String, i32>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub playstyle: String,
    #[serde(default)]
    pub threat_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamPetBuild {
    pub pet_name: String,
    #[serde(default = "default_nature")]
    pub nature: String,
    #[serde(default)]
    pub ivs: Vec<String>, // up to 3 stat keys e.g. ["hp", "matk", "spd"]
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub bloodline: String,
    #[serde(default)]
    pub is_boss_form: bool,
    #[serde(default)]
    pub hp_max_override: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact_speed: Option<i32>,
}

fn default_nature() -> String {
    "平衡".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserTeamConfig {
    pub team_name: String,
    pub slots: Vec<TeamPetBuild>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaTeamSlot {
    pub pet_name: String,
    pub role: String,
    pub nature: String,
    #[serde(default)]
    pub ivs: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub bloodline: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaTeamPreset {
    pub id: String,
    pub name: String,
    pub tier: String,
    pub season: String,
    pub playstyle: String,
    pub summary: String,
    #[serde(default)]
    pub tips: Vec<String>,
    pub slots: Vec<MetaTeamSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchCandidate {
    pub pet_name: String,
    pub types: Vec<String>,
    pub defensive_mult: f64,
    pub offensive_mult: f64,
    pub speed_est: i32,
    pub score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoiBoxJson {
    #[serde(rename = "box")]
    pub box_coords: [f32; 4],
    #[serde(default)]
    pub angle: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRoiJson {
    pub slot: usize,
    pub cost: RoiBoxJson,
    pub power: RoiBoxJson,
    pub name: RoiBoxJson,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoiConfig {
    pub self_name: RoiBoxJson,
    pub self_level: RoiBoxJson,
    pub self_hp: RoiBoxJson,
    pub self_energy_hud: RoiBoxJson,
    pub self_energy_bottom: RoiBoxJson,
    pub enemy_name: RoiBoxJson,
    pub enemy_level: RoiBoxJson,
    pub enemy_hp_pct: RoiBoxJson,
    pub enemy_energy_hud: RoiBoxJson,
    pub scene_lead_marker: RoiBoxJson,
    pub scene_lead_confirm: RoiBoxJson,
    pub scene_gather_label: RoiBoxJson,
    pub banner_self_action: RoiBoxJson,
    pub banner_enemy_action: RoiBoxJson,
    #[serde(default = "default_self_team_dots")]
    pub self_team_dots: RoiBoxJson,
    #[serde(default = "default_enemy_team_dots")]
    pub enemy_team_dots: RoiBoxJson,
    #[serde(default = "default_btn_switch")]
    pub btn_switch: RoiBoxJson,
    #[serde(default = "default_btn_skill")]
    pub btn_skill: RoiBoxJson,
    pub lead_slots: Vec<RoiBoxJson>,
    #[serde(default)]
    pub lead_hp_slots: Vec<RoiBoxJson>,
    pub skills: Vec<SkillRoiJson>,
}

fn default_self_team_dots() -> RoiBoxJson {
    RoiBoxJson {
        box_coords: [0.054, 0.088, 0.132, 0.120],
        angle: 0.0,
    }
}

fn default_enemy_team_dots() -> RoiBoxJson {
    RoiBoxJson {
        box_coords: [0.896, 0.088, 0.985, 0.120],
        angle: 0.0,
    }
}

fn default_btn_switch() -> RoiBoxJson {
    RoiBoxJson {
        box_coords: [0.880, 0.875, 0.928, 0.955],
        angle: 0.0,
    }
}

fn default_btn_skill() -> RoiBoxJson {
    RoiBoxJson {
        box_coords: [0.930, 0.875, 0.978, 0.955],
        angle: 0.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BattleScene {
    #[default]
    Overworld,
    LeadSelection,
    BattleTurnReady,
    BattleAnimation,
    SwitchMenu,
    ForcedSwitch,
    EnemyFainted,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SpeedCompareReading {
    pub self_speed: Option<i32>,
    pub enemy_speed_range: Option<(i32, i32)>,
    #[serde(default)]
    pub self_speed_trend: Option<String>, // "up" | "down"
    #[serde(default)]
    pub raw_self: String,
    #[serde(default)]
    pub raw_enemy: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BannerEvent {
    pub side: String, // "self" | "enemy"
    pub kind: String, // "cast" | "summon"
    pub pet_name: String,
    pub skill_name: Option<String>,
    pub cost: Option<i32>,
    pub raw_text: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SkillSlotState {
    pub slot: usize,
    pub raw_name: String,
    pub name: String,
    pub cost: Option<i32>,
    pub live_power: Option<i32>,
    pub raw_power: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UnitState {
    pub raw_name: String,
    pub name: String,
    pub level: i32,
    pub hp_current: Option<i32>,
    pub hp_max: Option<i32>,
    pub hp_percent: Option<f64>,
    pub energy: Option<i32>,
    pub energy_max: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AutoTeamSlot {
    pub pet_name: String,
    pub hp_max: Option<i32>,
    pub inferred_hp_iv: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BattleState {
    pub scene: BattleScene,
    pub self_unit: UnitState,
    pub enemy_unit: UnitState,
    pub self_skills: Vec<SkillSlotState>,
    pub enemy_observed_skills: Vec<String>,
    pub banner_events: Vec<BannerEvent>,
    pub enemy_revealed_pets: Vec<String>,
    pub auto_team_pets: Vec<String>,
    #[serde(default)]
    pub auto_team_slots: Vec<AutoTeamSlot>,
    #[serde(default)]
    pub enemy_defense_on_cd: bool,
    #[serde(default)]
    pub speed_compare: Option<SpeedCompareReading>,
    #[serde(default)]
    pub self_exact_speed: Option<i32>,
    #[serde(default)]
    pub enemy_exact_speed_range: Option<(i32, i32)>,
    #[serde(default)]
    pub self_fainted_count: u8,
    #[serde(default)]
    pub enemy_fainted_count: u8,
    #[serde(default)]
    pub self_fainted_pets: Vec<String>,
    #[serde(default)]
    pub enemy_fainted_pets: Vec<String>,
    pub frame_size: (u32, u32),
    pub timestamp: String,
    pub raw_ocr: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DamageEstimate {
    pub min_dmg: i32,
    pub max_dmg: i32,
    pub min_pct: f64,
    pub max_pct: f64,
    pub type_mult: f64,
    pub stab: f64,
    pub effective_power: i32,
    pub is_ko_guaranteed: bool,
    pub is_ko_possible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEvaluation {
    pub slot: usize,
    pub name: String,
    pub skill_type: String,
    pub category: String,
    pub cost: i32,
    pub live_power: Option<i32>,
    pub affordable: bool,
    pub score: f64,
    #[serde(default)]
    pub expected_ev: Option<f64>,
    #[serde(default)]
    pub worst_case_score: Option<f64>,
    pub type_mult: Option<f64>,
    pub damage: Option<DamageEstimate>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferredSet {
    pub set_name: String,
    pub probability: f64,
    pub nature: String,
    pub skills: Vec<String>,
    pub unrevealed_skills: Vec<String>,
    pub playstyle: String,
    pub threat_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnemyThreat {
    pub skill: String,
    #[serde(rename = "type")]
    pub skill_type: String,
    pub cost: i32,
    pub usable_now: bool,
    pub min_dmg: i32,
    pub max_dmg: i32,
    pub min_pct: f64,
    pub max_pct: f64,
    pub type_mult: f64,
    pub is_ko_possible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudBadge {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub kind: String, // "skill" | "enemy" | "summary" | "switch"
    pub rank: Option<usize>,
    pub title: String,
    pub detail: String,
    pub accent: String, // "best" | "ko" | "warn" | "neutral"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KillLineInfo {
    pub enemy_phys_power_needed: i32,
    pub enemy_magic_power_needed: i32,
    pub self_phys_power_needed: i32,
    pub self_magic_power_needed: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnemyCounterSkill {
    pub name: String,
    pub category: String,
    pub cost: i32,
    pub effect_summary: String,
    pub is_observed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WishImpactPreview {
    pub bloodline: String,
    pub category: String,
    pub type_mult: f64,
    pub base_min_pct: f64,
    pub base_max_pct: f64,
    pub counter_min_pct: f64,
    pub counter_max_pct: f64,
    pub counter_can_ko: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimActionRec {
    pub label: String,
    pub action_kind: String,
    pub visit_pct: f64,
    pub winrate_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimAdvice {
    pub engine_label: String,
    pub winrate_pct: f64,
    pub top_actions: Vec<SimActionRec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BattleAdvice {
    pub self_name: String,
    pub self_types: Vec<String>,
    pub enemy_name: String,
    pub enemy_types: Vec<String>,
    pub speed_comparison: String,
    pub self_speed_est: i32,
    pub enemy_speed_range: (i32, i32),
    pub matchup_notes: Vec<String>,
    pub inferred_sets: Vec<InferredSet>,
    pub enemy_top_threats: Vec<EnemyThreat>,
    pub skill_evaluations: Vec<SkillEvaluation>,
    pub switch_recommendations: Vec<SwitchCandidate>,
    #[serde(default)]
    pub tactical_notes: Vec<String>,
    #[serde(default)]
    pub kill_line: Option<KillLineInfo>,
    #[serde(default)]
    pub enemy_counter_pool: Vec<EnemyCounterSkill>,
    #[serde(default)]
    pub wish_impact: Option<WishImpactPreview>,
    #[serde(default)]
    pub sim_advice: Option<SimAdvice>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HudStatusPayload {
    pub active: bool,
    pub window_found: bool,
    pub window_title: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisPayload {
    pub state: BattleState,
    pub advice: BattleAdvice,
    pub hud_badges: Vec<HudBadge>,
    pub recent_events: Vec<BannerEvent>,
    #[serde(default)]
    pub live_team: Option<UserTeamConfig>,
    #[serde(default)]
    pub is_random_team_mode: bool,
    pub source_label: String,
    pub latency_ms: u64,
}

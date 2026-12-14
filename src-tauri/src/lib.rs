pub mod advisor;
pub mod damage;
pub mod dispatcher;
pub mod knowledge;
pub mod memory;
pub mod models;
pub mod replay;
pub mod sim_bridge;
pub mod team;
pub mod vision;

#[cfg(test)]
mod tests;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use dispatcher::{align_hud_to_rect, build_hud_status, spawn_live_loop, AppEngine, GAME_KEYWORDS};
use knowledge::{resolve_project_root, KnowledgeBase};
use memory::MatchMemory;
use models::{
    AnalysisPayload, HudStatusPayload, MetaTeamPreset, PetData, SkillData, TeamPetBuild,
    UserTeamConfig,
};
use sim_bridge::SimRuntime;
use std::fs;
use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use vision::capture::{find_game_window, load_image_rgb};
use vision::parser::BattleScreenParser;

struct ManagedEngine(Arc<AppEngine>);

#[tauri::command]
fn get_knowledge_summary(engine: State<'_, ManagedEngine>) -> serde_json::Value {
    let mut pets: Vec<&PetData> = engine.0.kb.pets.values().collect();
    pets.sort_by(|a, b| a.name.cmp(&b.name));
    serde_json::json!({
        "types": engine.0.kb.types,
        "type_chart": engine.0.kb.type_chart,
        "pets": pets.iter().take(40).collect::<Vec<_>>(),
        "pet_names": pets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        "pet_count": engine.0.kb.pets.len(),
        "skill_count": engine.0.kb.skills.len(),
        "ability_count": engine.0.kb.abilities.len(),
        "mark_count": engine.0.kb.marks.len(),
        "abilities": engine.0.kb.abilities,
        "marks": engine.0.kb.marks,
        "meta_set_pets": engine.0.kb.meta_sets.keys().collect::<Vec<_>>(),
    })
}

#[tauri::command]
fn search_dex(
    engine: State<'_, ManagedEngine>,
    query: String,
    limit: Option<usize>,
) -> serde_json::Value {
    let q = query.trim().to_lowercase();
    let max_items = limit.unwrap_or(40).clamp(1, 100);

    let mut pets: Vec<&PetData> = engine
        .0
        .kb
        .pets
        .values()
        .filter(|p| {
            q.is_empty()
                || p.name.to_lowercase().contains(&q)
                || p.types.iter().any(|t| t.to_lowercase().contains(&q))
                || p.aliases.iter().any(|a| a.to_lowercase().contains(&q))
        })
        .collect();
    pets.sort_by(|a, b| a.name.cmp(&b.name));
    pets.truncate(max_items);

    let mut skills: Vec<&SkillData> = engine
        .0
        .kb
        .skills
        .values()
        .filter(|s| {
            q.is_empty()
                || s.name.to_lowercase().contains(&q)
                || s.skill_type.to_lowercase().contains(&q)
                || s.effect_summary.to_lowercase().contains(&q)
        })
        .collect();
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills.truncate(max_items);

    serde_json::json!({
        "pets": pets,
        "skills": skills,
    })
}

#[tauri::command]
fn get_pet_detail(
    engine: State<'_, ManagedEngine>,
    pet_name: String,
) -> Result<serde_json::Value, String> {
    let pet = engine
        .0
        .kb
        .get_pet(&pet_name)
        .ok_or_else(|| format!("未找到精灵: {pet_name}"))?;
    let mut learnset: Vec<&SkillData> = engine
        .0
        .kb
        .pet_learnsets
        .get(&pet.name)
        .map(|names| {
            names
                .iter()
                .filter_map(|sn| engine.0.kb.skills.get(sn))
                .collect()
        })
        .unwrap_or_default();
    learnset.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.name.cmp(&b.name)));
    let meta_sets = engine
        .0
        .kb
        .meta_sets
        .get(&pet.name)
        .cloned()
        .unwrap_or_default();
    Ok(serde_json::json!({
        "pet": pet,
        "learnset": learnset,
        "meta_sets": meta_sets,
    }))
}

#[tauri::command]
fn get_user_team(engine: State<'_, ManagedEngine>) -> UserTeamConfig {
    engine
        .0
        .user_team
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| team::default_user_team())
}

#[tauri::command]
fn save_user_team(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    team_cfg: UserTeamConfig,
) -> Result<Option<AnalysisPayload>, String> {
    team::save_user_team(&engine.0.project_root, &team_cfg)?;
    if let Ok(mut g) = engine.0.user_team.lock() {
        *g = team_cfg.clone();
    }
    let prev = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    if let Some(mut p) = prev {
        let (advice, badges) = advisor::TacticalAdvisor::analyze(
            &engine.0.kb,
            &p.state,
            &engine.0.parser.rois,
            Some(&team_cfg),
            engine.0.sim_runtime.as_ref(),
        );
        p.advice = advice;
        p.hud_badges = badges;
        p.live_team = Some(team_cfg);
        p.is_random_team_mode = false;
        if let Ok(mut lp) = engine.0.last_payload.lock() {
            *lp = Some(p.clone());
        }
        let _ = app.emit("battle-update", &p);
        return Ok(Some(p));
    }
    Ok(None)
}

#[tauri::command]
fn detect_game_window() -> serde_json::Value {
    match find_game_window(&["洛克王国", "Roco"]) {
        Some(w) => serde_json::json!({
            "found": true,
            "title": w.title,
            "width": w.rect.width,
            "height": w.rect.height,
            "left": w.rect.left,
            "top": w.rect.top,
        }),
        None => serde_json::json!({ "found": false }),
    }
}

#[tauri::command]
fn get_sample_image_data_url(engine: State<'_, ManagedEngine>) -> Result<String, String> {
    let p = engine.0.project_root.join("samples").join("pvp_sample_duck.jpg");
    let bytes = fs::read(&p).map_err(|e| format!("Failed to read sample image: {e}"))?;
    Ok(format!("data:image/jpeg;base64,{}", B64.encode(bytes)))
}

#[tauri::command]
fn analyze_sample_image(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    observed_skills: Option<Vec<String>>,
) -> Result<AnalysisPayload, String> {
    let p = engine.0.project_root.join("samples").join("pvp_sample_duck.jpg");
    let img = load_image_rgb(&p)?;
    let payload = engine
        .0
        .analyze_rgb(&img, "示例截图: pvp_sample_duck.jpg".to_string(), observed_skills);
    let _ = app.emit("battle-update", &payload);
    Ok(payload)
}

#[tauri::command]
fn analyze_image_file(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    path: String,
    observed_skills: Option<Vec<String>>,
) -> Result<AnalysisPayload, String> {
    let p = PathBuf::from(&path);
    let img = load_image_rgb(&p)?;
    let label = format!(
        "本地截图: {}",
        p.file_name().and_then(|s| s.to_str()).unwrap_or(&path)
    );
    let payload = engine.0.analyze_rgb(&img, label, observed_skills);
    let _ = app.emit("battle-update", &payload);
    Ok(payload)
}

#[tauri::command]
fn set_observed_enemy_skills(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    skills: Vec<String>,
) -> Result<Option<AnalysisPayload>, String> {
    if let Ok(mut g) = engine.0.observed_skills.lock() {
        *g = skills.clone();
    }
    let prev = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    if let Some(mut p) = prev {
        p.state.enemy_observed_skills = skills
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| engine.0.kb.match_skill(&s).unwrap_or(s))
            .collect();
        let team_guard = engine.0.user_team.lock().ok().map(|g| g.clone());
        let (advice, badges) = advisor::TacticalAdvisor::analyze(
            &engine.0.kb,
            &p.state,
            &engine.0.parser.rois,
            team_guard.as_ref(),
            engine.0.sim_runtime.as_ref(),
        );
        p.advice = advice;
        p.hud_badges = badges;
        if let Ok(mut lp) = engine.0.last_payload.lock() {
            *lp = Some(p.clone());
        }
        let _ = app.emit("battle-update", &p);
        return Ok(Some(p));
    }
    Ok(None)
}

#[tauri::command]
fn start_live_capture(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    interval_ms: Option<u64>,
    observed_skills: Option<Vec<String>>,
) -> Result<bool, String> {
    if let Some(obs) = observed_skills {
        if let Ok(mut g) = engine.0.observed_skills.lock() {
            *g = obs;
        }
    }
    spawn_live_loop(app, engine.0.clone(), interval_ms.unwrap_or(180));
    Ok(true)
}

#[tauri::command]
fn stop_live_capture(engine: State<'_, ManagedEngine>) -> bool {
    engine.0.live_running.store(false, Ordering::SeqCst);
    true
}

#[tauri::command]
fn start_assistant(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    interval_ms: Option<u64>,
    observed_skills: Option<Vec<String>>,
) -> Result<HudStatusPayload, String> {
    if let Some(obs) = observed_skills {
        if let Ok(mut g) = engine.0.observed_skills.lock() {
            *g = obs;
        }
    }
    let detected = find_game_window(&GAME_KEYWORDS);
    let status = build_hud_status(true, detected.as_ref());
    if let Ok(mut g) = engine.0.hud_status.lock() {
        *g = status.clone();
    }
    if let Some(hud) = app.get_webview_window("hud") {
        align_hud_to_rect(&app, detected.as_ref().map(|d| d.rect));
        let _ = hud.show();
    }
    let _ = app.emit("hud-status", &status);
    if let Some(last) = engine.0.last_payload.lock().ok().and_then(|g| g.clone()) {
        let _ = app.emit("battle-update", &last);
    }
    spawn_live_loop(app, engine.0.clone(), interval_ms.unwrap_or(180));
    Ok(status)
}

#[tauri::command]
fn stop_assistant(app: AppHandle, engine: State<'_, ManagedEngine>) -> HudStatusPayload {
    engine.0.live_running.store(false, Ordering::SeqCst);
    let mut status = engine
        .0
        .hud_status
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    status.active = false;
    if let Ok(mut g) = engine.0.hud_status.lock() {
        *g = status.clone();
    }
    if let Some(hud) = app.get_webview_window("hud") {
        let _ = hud.hide();
    }
    let _ = app.emit("hud-status", &status);
    status
}

#[tauri::command]
fn get_hud_state(engine: State<'_, ManagedEngine>) -> (HudStatusPayload, Option<AnalysisPayload>) {
    let status = engine
        .0
        .hud_status
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let payload = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    (status, payload)
}

#[tauri::command]
fn set_hud_visible(app: AppHandle, engine: State<'_, ManagedEngine>, visible: bool) -> Result<(), String> {
    let Some(hud) = app.get_webview_window("hud") else {
        return Err("HUD window not found".to_string());
    };
    if visible {
        let detected = find_game_window(&GAME_KEYWORDS);
        align_hud_to_rect(&app, detected.as_ref().map(|d| d.rect));
        let active = engine.0.live_running.load(Ordering::SeqCst);
        let status = build_hud_status(active, detected.as_ref());
        if let Ok(mut g) = engine.0.hud_status.lock() {
            *g = status.clone();
        }
        hud.show().map_err(|e| e.to_string())?;
        let _ = app.emit("hud-status", &status);
        if let Some(last) = engine.0.last_payload.lock().ok().and_then(|g| g.clone()) {
            let _ = app.emit("battle-update", &last);
        }
    } else {
        hud.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn reset_match_memory(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
) -> Result<Option<AnalysisPayload>, String> {
    if let Ok(mut mem) = engine.0.match_memory.lock() {
        mem.reset();
    }
    if let Ok(mut obs) = engine.0.observed_skills.lock() {
        obs.clear();
    }
    let prev = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    if let Some(mut p) = prev {
        p.state.enemy_observed_skills.clear();
        p.state.enemy_revealed_pets.clear();
        p.state.auto_team_pets.clear();
        p.state.auto_team_slots.clear();
        p.state.speed_compare = None;
        p.state.self_exact_speed = None;
        p.state.enemy_exact_speed_range = None;
        p.state.self_fainted_count = 0;
        p.state.enemy_fainted_count = 0;
        p.state.self_fainted_pets.clear();
        p.state.enemy_fainted_pets.clear();
        p.recent_events.clear();
        let team_guard = engine.0.user_team.lock().ok().map(|g| g.clone());
        let (advice, badges) = advisor::TacticalAdvisor::analyze(
            &engine.0.kb,
            &p.state,
            &engine.0.parser.rois,
            team_guard.as_ref(),
            engine.0.sim_runtime.as_ref(),
        );
        p.advice = advice;
        p.hud_badges = badges;
        p.live_team = team_guard;
        p.is_random_team_mode = false;
        if let Ok(mut lp) = engine.0.last_payload.lock() {
            *lp = Some(p.clone());
        }
        let _ = app.emit("battle-update", &p);
        return Ok(Some(p));
    }
    Ok(None)
}

#[tauri::command]
fn calc_starfall_damage(stacks: u32) -> u32 {
    damage::starfall_execute_damage(stacks)
}

#[tauri::command]
fn save_match_replay(
    engine: State<'_, ManagedEngine>,
    outcome: Option<String>,
) -> Result<String, String> {
    let mut replay = engine
        .0
        .match_memory
        .lock()
        .map_err(|_| "Failed to lock match memory".to_string())?
        .current_replay
        .clone();
    if let Some(o) = outcome {
        if !o.trim().is_empty() {
            replay.outcome = o.trim().to_string();
        }
    }
    if replay.self_team.is_empty() {
        if let Ok(team) = engine.0.user_team.lock() {
            replay.self_team = team
                .slots
                .iter()
                .map(|s| s.pet_name.clone())
                .filter(|n| !n.is_empty())
                .collect();
        }
    }
    replay::save_replay(&engine.0.project_root, &replay)
}

#[tauri::command]
fn list_match_replays(engine: State<'_, ManagedEngine>) -> Vec<replay::ReplaySummary> {
    replay::list_replays(&engine.0.project_root)
}

#[tauri::command]
fn update_live_team_slot(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    pet_name: String,
    nature: String,
    ivs: Vec<String>,
    bloodline: Option<String>,
) -> Result<Option<AnalysisPayload>, String> {
    let saved_team = engine
        .0
        .user_team
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| team::default_user_team());

    let (effective_team, is_rand) = {
        let mut mem = engine
            .0
            .match_memory
            .lock()
            .map_err(|_| "Failed to lock match memory".to_string())?;
        let canon = engine
            .0
            .kb
            .match_pet(&pet_name)
            .unwrap_or_else(|| pet_name.clone());
        mem.set_live_override(TeamPetBuild {
            pet_name: canon,
            nature,
            ivs,
            skills: vec![],
            bloodline: bloodline.unwrap_or_default(),
            is_boss_form: false,
            hp_max_override: None,
            exact_speed: None,
        });
        mem.effective_team(&saved_team, &engine.0.kb)
    };

    let prev = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    if let Some(mut p) = prev {
        let (advice, badges) = advisor::TacticalAdvisor::analyze(
            &engine.0.kb,
            &p.state,
            &engine.0.parser.rois,
            Some(&effective_team),
            engine.0.sim_runtime.as_ref(),
        );
        p.advice = advice;
        p.hud_badges = badges;
        p.live_team = Some(effective_team);
        p.is_random_team_mode = is_rand;
        if let Ok(mut lp) = engine.0.last_payload.lock() {
            *lp = Some(p.clone());
        }
        let _ = app.emit("battle-update", &p);
        return Ok(Some(p));
    }
    Ok(None)
}

#[tauri::command]
fn apply_live_team_to_preset(engine: State<'_, ManagedEngine>) -> Result<UserTeamConfig, String> {
    let saved_team = engine
        .0
        .user_team
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| team::default_user_team());

    let (mut effective, _) = engine
        .0
        .match_memory
        .lock()
        .map_err(|_| "Failed to lock match memory".to_string())?
        .effective_team(&saved_team, &engine.0.kb);

    if effective.slots.is_empty() {
        return Err("当前暂无已识别的本局阵容".to_string());
    }
    while effective.slots.len() < 6 {
        let idx = effective.slots.len();
        if let Some(fallback) = saved_team.slots.get(idx) {
            effective.slots.push(fallback.clone());
        } else {
            break;
        }
    }
    effective.team_name = "我的主力固定队".to_string();
    team::save_user_team(&engine.0.project_root, &effective)?;
    if let Ok(mut g) = engine.0.user_team.lock() {
        *g = effective.clone();
    }
    Ok(effective)
}

pub fn load_meta_teams(project_root: &std::path::Path) -> Vec<MetaTeamPreset> {
    let path = project_root.join("data").join("meta_teams.json");
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

#[tauri::command]
fn get_meta_teams(engine: State<'_, ManagedEngine>) -> Vec<MetaTeamPreset> {
    load_meta_teams(&engine.0.project_root)
}

#[tauri::command]
fn toggle_pet_fainted(
    app: AppHandle,
    engine: State<'_, ManagedEngine>,
    side: String,
    pet_name: String,
) -> Result<Option<AnalysisPayload>, String> {
    let saved_team = engine
        .0
        .user_team
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| team::default_user_team());

    let (effective_team, is_rand, self_fainted, enemy_fainted) = {
        let mut mem = engine
            .0
            .match_memory
            .lock()
            .map_err(|_| "Failed to lock match memory".to_string())?;
        mem.toggle_fainted(&side, &pet_name, &engine.0.kb);
        let (eff_team, is_r) = mem.effective_team(&saved_team, &engine.0.kb);
        (
            eff_team,
            is_r,
            mem.self_fainted_pets.clone(),
            mem.enemy_fainted_pets.clone(),
        )
    };

    let prev = engine.0.last_payload.lock().ok().and_then(|g| g.clone());
    if let Some(mut p) = prev {
        p.state.self_fainted_pets = self_fainted.clone();
        p.state.enemy_fainted_pets = enemy_fainted.clone();
        if side == "enemy" {
            p.state.enemy_fainted_count = enemy_fainted.len().min(6) as u8;
        } else {
            p.state.self_fainted_count = self_fainted.len().min(6) as u8;
        }
        let (advice, badges) = advisor::TacticalAdvisor::analyze(
            &engine.0.kb,
            &p.state,
            &engine.0.parser.rois,
            Some(&effective_team),
            engine.0.sim_runtime.as_ref(),
        );
        p.advice = advice;
        p.hud_badges = badges;
        p.live_team = Some(effective_team);
        p.is_random_team_mode = is_rand;
        if let Ok(mut lp) = engine.0.last_payload.lock() {
            *lp = Some(p.clone());
        }
        let _ = app.emit("battle-update", &p);
        return Ok(Some(p));
    }
    Ok(None)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let root = resolve_project_root();
    let data_dir = root.join("data");
    let kb = KnowledgeBase::load_from_dir(&data_dir)
        .expect("Failed to load data/roco_world.db or JSON fallback");
    let sim_runtime = SimRuntime::load(&data_dir);
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &data_dir.join("models"),
    )
    .expect("Failed to load ROI config or PP-OCRv4 models");
    let user_team = team::load_user_team(&root);

    let engine = Arc::new(AppEngine {
        kb,
        parser,
        sim_runtime,
        project_root: root,
        observed_skills: Mutex::new(Vec::new()),
        user_team: Mutex::new(user_team),
        match_memory: Mutex::new(MatchMemory::default()),
        last_payload: Mutex::new(None),
        hud_status: Mutex::new(HudStatusPayload::default()),
        live_running: Arc::new(AtomicBool::new(false)),
    });

    tauri::Builder::default()
        .manage(ManagedEngine(engine))
        .invoke_handler(tauri::generate_handler![
            get_knowledge_summary,
            search_dex,
            get_pet_detail,
            get_user_team,
            save_user_team,
            detect_game_window,
            get_sample_image_data_url,
            analyze_sample_image,
            analyze_image_file,
            set_observed_enemy_skills,
            start_assistant,
            stop_assistant,
            get_hud_state,
            start_live_capture,
            stop_live_capture,
            set_hud_visible,
            reset_match_memory,
            calc_starfall_damage,
            save_match_replay,
            list_match_replays,
            update_live_team_slot,
            apply_live_team_to_preset,
            toggle_pet_fainted,
            get_meta_teams,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

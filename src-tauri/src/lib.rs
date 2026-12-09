pub mod advisor;
pub mod damage;
pub mod dispatcher;
pub mod knowledge;
pub mod models;
pub mod vision;

#[cfg(test)]
mod tests;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use dispatcher::{align_hud_to_rect, spawn_live_loop, AppEngine};
use knowledge::{resolve_project_root, KnowledgeBase};
use models::{AnalysisPayload, PetData};
use std::fs;
use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, atomic::Ordering, Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use vision::capture::{find_game_window_rect, load_image_rgb};
use vision::parser::BattleScreenParser;

struct ManagedEngine(Arc<AppEngine>);

#[tauri::command]
fn get_knowledge_summary(engine: State<'_, ManagedEngine>) -> serde_json::Value {
    let mut pets: Vec<&PetData> = engine.0.kb.pets.values().collect();
    pets.sort_by(|a, b| a.name.cmp(&b.name));
    serde_json::json!({
        "types": engine.0.kb.types,
        "type_chart": engine.0.kb.type_chart,
        "pets": pets,
        "skill_count": engine.0.kb.skills.len(),
        "meta_set_pets": engine.0.kb.meta_sets.keys().collect::<Vec<_>>(),
    })
}

#[tauri::command]
fn detect_game_window() -> serde_json::Value {
    match find_game_window_rect(&["洛克王国", "Roco"]) {
        Some(r) => serde_json::json!({
            "found": true,
            "width": r.width,
            "height": r.height,
            "left": r.left,
            "top": r.top,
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
        let (advice, badges) =
            advisor::TacticalAdvisor::analyze(&engine.0.kb, &p.state, &engine.0.parser.rois);
        p.advice = advice;
        p.hud_badges = badges;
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
    spawn_live_loop(app, engine.0.clone(), interval_ms.unwrap_or(450));
    Ok(true)
}

#[tauri::command]
fn stop_live_capture(engine: State<'_, ManagedEngine>) -> bool {
    engine.0.live_running.store(false, Ordering::SeqCst);
    true
}

#[tauri::command]
fn set_hud_visible(app: AppHandle, engine: State<'_, ManagedEngine>, visible: bool) -> Result<(), String> {
    let Some(hud) = app.get_webview_window("hud") else {
        return Err("HUD window not found".to_string());
    };
    if visible {
        let rect = find_game_window_rect(&["洛克王国", "Roco"]);
        align_hud_to_rect(&app, rect);
        let _ = hud.set_ignore_cursor_events(true);
        hud.show().map_err(|e| e.to_string())?;
        if let Some(last) = engine.0.last_payload.lock().ok().and_then(|g| g.clone()) {
            let _ = app.emit("battle-update", &last);
        }
    } else {
        hud.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn calc_starfall_damage(stacks: u32) -> u32 {
    damage::starfall_execute_damage(stacks)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let root = resolve_project_root();
    let kb = KnowledgeBase::load_from_dir(&root.join("data"))
        .expect("Failed to load data/*.json knowledge base");
    let parser = BattleScreenParser::load(
        &root.join("config").join("rois_16_9.json"),
        &root.join("data").join("models"),
    )
    .expect("Failed to load ROI config or PP-OCRv4 models");

    let engine = Arc::new(AppEngine {
        kb,
        parser,
        project_root: root,
        observed_skills: Mutex::new(Vec::new()),
        last_payload: Mutex::new(None),
        live_running: Arc::new(AtomicBool::new(false)),
    });

    tauri::Builder::default()
        .manage(ManagedEngine(engine))
        .invoke_handler(tauri::generate_handler![
            get_knowledge_summary,
            detect_game_window,
            get_sample_image_data_url,
            analyze_sample_image,
            analyze_image_file,
            set_observed_enemy_skills,
            start_live_capture,
            stop_live_capture,
            set_hud_visible,
            calc_starfall_damage,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

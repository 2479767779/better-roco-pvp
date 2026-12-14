use crate::advisor::TacticalAdvisor;
use crate::knowledge::KnowledgeBase;
use crate::memory::MatchMemory;
use crate::models::{AnalysisPayload, HudStatusPayload, UserTeamConfig};
use crate::sim_bridge::SimRuntime;
use crate::vision::capture::{
    capture_screen_with_window, exclude_hwnd_from_capture, CaptureRect, DetectedWindow,
};
use crate::vision::parser::BattleScreenParser;
use crate::vision::stability::FrameStabilityGate;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};

pub const GAME_KEYWORDS: [&str; 2] = ["洛克王国", "Roco"];

pub struct AppEngine {
    pub kb: KnowledgeBase,
    pub parser: BattleScreenParser,
    pub sim_runtime: Option<SimRuntime>,
    pub project_root: std::path::PathBuf,
    pub observed_skills: Mutex<Vec<String>>,
    pub user_team: Mutex<UserTeamConfig>,
    pub match_memory: Mutex<MatchMemory>,
    pub last_payload: Mutex<Option<AnalysisPayload>>,
    pub hud_status: Mutex<HudStatusPayload>,
    pub live_running: Arc<AtomicBool>,
}

impl AppEngine {
    pub fn analyze_rgb(
        &self,
        img: &image::RgbImage,
        source_label: String,
        observed_override: Option<Vec<String>>,
    ) -> AnalysisPayload {
        let t0 = Instant::now();
        let mut state = self.parser.parse(img, &self.kb);

        let manual_obs = match observed_override {
            Some(list) => list,
            None => self
                .observed_skills
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default(),
        };
        let manual_canon: Vec<String> = manual_obs
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| self.kb.match_skill(&s).unwrap_or(s))
            .collect();

        let saved_team = self
            .user_team
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| crate::team::default_user_team());

        let (effective_team, is_random_team_mode, recent_events) =
            if let Ok(mut mem) = self.match_memory.lock() {
                mem.update_from_state(&state, &self.kb);
                if state.self_unit.name.is_empty()
                    && state.speed_compare.is_some()
                    && !mem.last_self_pet.is_empty()
                {
                    state.self_unit.name = mem.last_self_pet.clone();
                }
                state.enemy_observed_skills =
                    mem.observed_skills_for_enemy(&state.enemy_unit.name, &manual_canon);
                state.enemy_revealed_pets = mem.enemy_revealed_pets.clone();
                state.enemy_defense_on_cd = mem.enemy_defense_on_cd;
                state.self_exact_speed = mem
                    .self_exact_speed_by_pet
                    .get(&state.self_unit.name)
                    .copied()
                    .or_else(|| state.speed_compare.as_ref().and_then(|s| s.self_speed));
                state.enemy_exact_speed_range = mem
                    .enemy_exact_speed_range_by_pet
                    .get(&state.enemy_unit.name)
                    .copied()
                    .or_else(|| state.speed_compare.as_ref().and_then(|s| s.enemy_speed_range));
                state.self_fainted_pets = mem.self_fainted_pets.clone();
                state.enemy_fainted_pets = mem.enemy_fainted_pets.clone();
                state.self_fainted_count = state
                    .self_fainted_count
                    .max(mem.self_fainted_pets.len().min(6) as u8);
                state.enemy_fainted_count = state
                    .enemy_fainted_count
                    .max(mem.enemy_fainted_pets.len().min(6) as u8);
                if state.auto_team_pets.is_empty() && !mem.auto_detected_team.is_empty() {
                    state.auto_team_pets = mem.auto_detected_team.clone();
                }
                if state.auto_team_slots.is_empty() && !mem.auto_team_slots.is_empty() {
                    state.auto_team_slots = mem.auto_team_slots.clone();
                }
                let (eff_team, is_rand) = mem.effective_team(&saved_team, &self.kb);
                (eff_team, is_rand, mem.recent_events.clone())
            } else {
                state.enemy_observed_skills = manual_canon;
                (saved_team, false, Vec::new())
            };

        let (advice, hud_badges) = TacticalAdvisor::analyze(
            &self.kb,
            &state,
            &self.parser.rois,
            Some(&effective_team),
            self.sim_runtime.as_ref(),
        );
        if let Ok(mut mem) = self.match_memory.lock() {
            mem.record_recommendation(&advice.summary);
        }
        let latency_ms = t0.elapsed().as_millis() as u64;
        let payload = AnalysisPayload {
            state,
            advice,
            hud_badges,
            recent_events,
            live_team: Some(effective_team),
            is_random_team_mode,
            source_label,
            latency_ms,
        };
        if let Ok(mut guard) = self.last_payload.lock() {
            *guard = Some(payload.clone());
        }
        payload
    }
}

pub fn build_hud_status(active: bool, detected: Option<&DetectedWindow>) -> HudStatusPayload {
    match detected {
        Some(w) => HudStatusPayload {
            active,
            window_found: true,
            window_title: w.title.clone(),
            width: w.rect.width,
            height: w.rect.height,
        },
        None => HudStatusPayload {
            active,
            window_found: false,
            window_title: "主屏幕回退模式".to_string(),
            width: 0,
            height: 0,
        },
    }
}

pub fn align_hud_to_rect(app: &AppHandle, rect: Option<CaptureRect>) {
    let Some(hud) = app.get_webview_window("hud") else {
        return;
    };
    if let Ok(h) = hud.hwnd() {
        exclude_hwnd_from_capture(h.0 as isize);
    }
    let _ = hud.set_ignore_cursor_events(true);
    let _ = hud.set_always_on_top(true);
    if let Some(r) = rect {
        let _ = hud.set_position(PhysicalPosition::new(r.left, r.top));
        let _ = hud.set_size(PhysicalSize::new(r.width.max(640) as u32, r.height.max(360) as u32));
    }
}

pub fn spawn_live_loop(app: AppHandle, engine: Arc<AppEngine>, interval_ms: u64) {
    if engine.live_running.swap(true, Ordering::SeqCst) {
        return;
    }
    let running = engine.live_running.clone();
    tauri::async_runtime::spawn(async move {
        let mut gate = FrameStabilityGate::new(1.8);
        let tick = Duration::from_millis(interval_ms.max(200));
        let mut last_rect: Option<CaptureRect> = None;
        let mut last_found: Option<bool> = None;

        while running.load(Ordering::SeqCst) {
            let eng = engine.clone();
            let res = tokio::task::spawn_blocking(move || {
                capture_screen_with_window(&GAME_KEYWORDS)
                    .map(|(img, detected, label)| (img, detected, label, eng))
            })
            .await;

            if let Ok(Ok((img, detected, label, eng))) = res {
                let rect = detected.as_ref().map(|d| d.rect);
                let found_now = detected.is_some();
                if rect != last_rect || last_found != Some(found_now) {
                    last_rect = rect;
                    last_found = Some(found_now);
                    align_hud_to_rect(&app, rect);
                    let status = build_hud_status(true, detected.as_ref());
                    if let Ok(mut g) = eng.hud_status.lock() {
                        *g = status.clone();
                    }
                    let _ = app.emit("hud-status", &status);
                }
                if gate.should_process(&img) {
                    let payload = tokio::task::spawn_blocking(move || {
                        eng.analyze_rgb(&img, label, None)
                    })
                    .await;
                    if let Ok(p) = payload {
                        let _ = app.emit("battle-update", &p);
                    }
                }
            }
            tokio::time::sleep(tick).await;
        }
    });
}

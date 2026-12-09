use crate::advisor::TacticalAdvisor;
use crate::knowledge::KnowledgeBase;
use crate::models::{AnalysisPayload, UserTeamConfig};
use crate::vision::capture::{capture_screen_rgb, CaptureRect};
use crate::vision::parser::BattleScreenParser;
use crate::vision::stability::FrameStabilityGate;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};

const GAME_KEYWORDS: [&str; 2] = ["洛克王国", "Roco"];

pub struct AppEngine {
    pub kb: KnowledgeBase,
    pub parser: BattleScreenParser,
    pub project_root: std::path::PathBuf,
    pub observed_skills: Mutex<Vec<String>>,
    pub user_team: Mutex<UserTeamConfig>,
    pub last_payload: Mutex<Option<AnalysisPayload>>,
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
        let obs = match observed_override {
            Some(list) => list,
            None => self
                .observed_skills
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default(),
        };
        state.enemy_observed_skills = obs
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .map(|s| self.kb.match_skill(&s).unwrap_or(s))
            .collect();

        let team_guard = self.user_team.lock().ok().map(|g| g.clone());
        let (advice, hud_badges) =
            TacticalAdvisor::analyze(&self.kb, &state, &self.parser.rois, team_guard.as_ref());
        let latency_ms = t0.elapsed().as_millis() as u64;
        let payload = AnalysisPayload {
            state,
            advice,
            hud_badges,
            source_label,
            latency_ms,
        };
        if let Ok(mut guard) = self.last_payload.lock() {
            *guard = Some(payload.clone());
        }
        payload
    }
}

pub fn align_hud_to_rect(app: &AppHandle, rect: Option<CaptureRect>) {
    let Some(hud) = app.get_webview_window("hud") else {
        return;
    };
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

        while running.load(Ordering::SeqCst) {
            let eng = engine.clone();
            let res = tokio::task::spawn_blocking(move || {
                capture_screen_rgb(&GAME_KEYWORDS).map(|(img, rect, label)| (img, rect, label, eng))
            })
            .await;

            if let Ok(Ok((img, rect, label, eng))) = res {
                align_hud_to_rect(&app, rect);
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

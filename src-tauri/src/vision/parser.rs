use crate::knowledge::KnowledgeBase;
use crate::models::{BattleState, RoiBoxJson, RoiConfig, SkillSlotState, UnitState};
use crate::vision::ocr::{
    crop_norm, parse_energy, parse_energy_pair, parse_hp_pair, parse_hp_percent, parse_level,
    parse_power, PpOcrEngine,
};
use chrono::Local;
use image::RgbImage;
use serde_json::json;
use std::fs;
use std::path::Path;

pub struct BattleScreenParser {
    pub rois: RoiConfig,
    ocr: PpOcrEngine,
}

impl BattleScreenParser {
    pub fn load(roi_path: &Path, models_dir: &Path) -> Result<Self, String> {
        let roi_str = fs::read_to_string(roi_path)
            .map_err(|e| format!("Failed to read ROI config {}: {e}", roi_path.display()))?;
        let rois: RoiConfig = serde_json::from_str(&roi_str)
            .map_err(|e| format!("Invalid ROI JSON: {e}"))?;
        let ocr = PpOcrEngine::load(models_dir)?;
        Ok(Self { rois, ocr })
    }

    fn read_roi(
        &self,
        img: &RgbImage,
        cfg: &RoiBoxJson,
        dark_bg: bool,
        numeric: bool,
        use_threshold: bool,
    ) -> String {
        let crop = crop_norm(img, cfg.box_coords);
        self.ocr
            .recognize(&crop, cfg.angle, dark_bg, numeric, use_threshold)
    }

    pub fn parse(&self, img: &RgbImage, kb: &KnowledgeBase) -> BattleState {
        let raw_self_name = self.read_roi(img, &self.rois.self_name, false, false, true);
        let raw_self_lvl = self.read_roi(img, &self.rois.self_level, true, true, true);
        let raw_self_hp = self.read_roi(img, &self.rois.self_hp, true, true, true);
        let raw_self_en_hud = self.read_roi(img, &self.rois.self_energy_hud, true, true, true);
        let raw_self_en_bot = self.read_roi(img, &self.rois.self_energy_bottom, true, true, true);

        let (hp_cur, hp_max) = parse_hp_pair(&raw_self_hp);
        let (en_bot, en_max) = parse_energy_pair(&raw_self_en_bot);
        let en_hud = parse_energy(&raw_self_en_hud);
        let energy = en_bot.or(en_hud);

        let self_hp_pct = match (hp_cur, hp_max) {
            (Some(c), Some(m)) if m > 0 => Some(((c as f64 / m as f64) * 1000.0).round() / 10.0),
            _ => None,
        };

        let self_unit = UnitState {
            raw_name: raw_self_name.clone(),
            name: kb.match_pet(&raw_self_name).unwrap_or(raw_self_name),
            level: parse_level(&raw_self_lvl),
            hp_current: hp_cur,
            hp_max,
            hp_percent: self_hp_pct,
            energy,
            energy_max: Some(en_max.unwrap_or(10)),
        };

        let raw_enemy_name = self.read_roi(img, &self.rois.enemy_name, false, false, true);
        let raw_enemy_lvl = self.read_roi(img, &self.rois.enemy_level, true, true, true);
        let raw_enemy_hp = self.read_roi(img, &self.rois.enemy_hp_pct, true, true, true);
        let raw_enemy_en = self.read_roi(img, &self.rois.enemy_energy_hud, true, true, true);

        let enemy_unit = UnitState {
            raw_name: raw_enemy_name.clone(),
            name: kb.match_pet(&raw_enemy_name).unwrap_or(raw_enemy_name),
            level: parse_level(&raw_enemy_lvl),
            hp_current: None,
            hp_max: None,
            hp_percent: parse_hp_percent(&raw_enemy_hp),
            energy: parse_energy(&raw_enemy_en),
            energy_max: Some(10),
        };

        let mut self_skills = Vec::new();
        let mut raw_skills_json = Vec::new();
        for sk_cfg in &self.rois.skills {
            let raw_name = self.read_roi(img, &sk_cfg.name, false, false, true);
            let raw_cost = self.read_roi(img, &sk_cfg.cost, true, true, true);
            let raw_pwr = self.read_roi(img, &sk_cfg.power, true, true, false);

            let canonical = kb.match_skill(&raw_name);
            let mut cost = parse_energy(&raw_cost);
            let mut live_power = parse_power(&raw_pwr);
            if let Some(canon) = &canonical {
                if let Some(sk_obj) = kb.get_skill(canon) {
                    if cost.is_none() {
                        cost = Some(sk_obj.cost);
                    }
                    if matches!(sk_obj.category.as_str(), "防御" | "状态") && sk_obj.power.is_none() {
                        live_power = None;
                    }
                }
            }

            self_skills.push(SkillSlotState {
                slot: sk_cfg.slot,
                raw_name: raw_name.clone(),
                name: canonical.unwrap_or(raw_name),
                cost,
                live_power,
                raw_power: raw_pwr.clone(),
            });
            raw_skills_json.push(json!({
                "slot": sk_cfg.slot,
                "name": self_skills.last().map(|s| s.raw_name.as_str()).unwrap_or(""),
                "cost": raw_cost,
                "power": raw_pwr,
            }));
        }

        BattleState {
            self_unit,
            enemy_unit,
            self_skills,
            enemy_observed_skills: Vec::new(),
            frame_size: (img.width(), img.height()),
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            raw_ocr: json!({
                "self": {
                    "name": self.rois.self_name.box_coords,
                    "hp": raw_self_hp,
                    "energy_hud": raw_self_en_hud,
                    "energy_bottom": raw_self_en_bot,
                },
                "enemy": {
                    "name": self.rois.enemy_name.box_coords,
                    "hp_pct": raw_enemy_hp,
                    "energy_hud": raw_enemy_en,
                },
                "skills": raw_skills_json,
            }),
        }
    }
}

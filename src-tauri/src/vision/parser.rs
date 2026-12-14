use crate::damage::infer_hp_iv_from_max_hp;
use crate::knowledge::KnowledgeBase;
use crate::models::{
    AutoTeamSlot, BannerEvent, BattleScene, BattleState, RoiBoxJson, RoiConfig, SkillSlotState,
    UnitState,
};
use crate::vision::ocr::{
    crop_norm, parse_energy, parse_energy_pair, parse_hp_pair, parse_hp_percent, parse_level,
    parse_power, PpOcrEngine,
};
use chrono::Local;
use image::RgbImage;
use regex::Regex;
use serde_json::json;
use std::fs;
use std::path::Path;

pub struct BattleScreenParser {
    pub rois: RoiConfig,
    ocr: PpOcrEngine,
}

fn strip_prefix_adjective(raw: &str) -> &str {
    if let Some(pos) = raw.rfind('的') {
        let tail = &raw[pos + '的'.len_utf8()..];
        if !tail.is_empty() {
            return tail;
        }
    }
    raw
}

fn parse_banner_text(
    raw: &str,
    side: &str,
    kb: &KnowledgeBase,
    ts: &str,
) -> Option<BannerEvent> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let cast_re = Regex::new(r"(.+?)\s*使出了\s*[★☆*食]?\s*(\d{1,2})?\s*([^\s！!。]+)").unwrap();
    if let Some(cap) = cast_re.captures(trimmed) {
        let pet_raw = strip_prefix_adjective(cap[1].trim());
        let cost = cap.get(2).and_then(|m| m.as_str().parse::<i32>().ok());
        let skill_raw = cap[3].trim();
        let pet_name = kb.match_pet(pet_raw).unwrap_or_else(|| pet_raw.to_string());
        let skill_name = kb
            .match_skill(skill_raw)
            .unwrap_or_else(|| skill_raw.to_string());
        return Some(BannerEvent {
            side: side.to_string(),
            kind: "cast".to_string(),
            pet_name,
            skill_name: Some(skill_name),
            cost,
            raw_text: trimmed.to_string(),
            timestamp: ts.to_string(),
        });
    }

    let summon_re = Regex::new(r"(.+?)\s*召唤了\s*([^\s！!。]+)").unwrap();
    if let Some(cap) = summon_re.captures(trimmed) {
        let pet_raw = strip_prefix_adjective(cap[2].trim());
        let pet_name = kb.match_pet(pet_raw).unwrap_or_else(|| pet_raw.to_string());
        return Some(BannerEvent {
            side: side.to_string(),
            kind: "summon".to_string(),
            pet_name,
            skill_name: None,
            cost: None,
            raw_text: trimmed.to_string(),
            timestamp: ts.to_string(),
        });
    }

    None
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

    pub fn parse_lead_team_slots(&self, img: &RgbImage, kb: &KnowledgeBase) -> Vec<AutoTeamSlot> {
        let mut slots = Vec::new();
        for (idx, slot_roi) in self.rois.lead_slots.iter().enumerate() {
            let mut raw = self.read_roi(img, slot_roi, true, false, true);
            if kb.match_pet(&raw).is_none() {
                let alt = self.read_roi(img, slot_roi, false, false, false);
                if kb.match_pet(&alt).is_some() {
                    raw = alt;
                }
            }
            if let Some(canon) = kb.match_pet(&raw) {
                if slots.iter().any(|s: &AutoTeamSlot| s.pet_name == canon) {
                    continue;
                }
                let mut hp_max = None;
                if let Some(hp_roi) = self.rois.lead_hp_slots.get(idx) {
                    let mut raw_hp = self.read_roi(img, hp_roi, true, true, true);
                    let (_, parsed) = parse_hp_pair(&raw_hp);
                    if parsed.is_some() {
                        hp_max = parsed;
                    } else {
                        raw_hp = self.read_roi(img, hp_roi, false, true, false);
                        let (_, alt_parsed) = parse_hp_pair(&raw_hp);
                        hp_max = alt_parsed;
                    }
                }
                let inferred_hp_iv = hp_max.and_then(|hp| {
                    kb.get_pet(&canon)
                        .map(|pet| infer_hp_iv_from_max_hp(pet, hp, 60))
                });
                slots.push(AutoTeamSlot {
                    pet_name: canon,
                    hp_max,
                    inferred_hp_iv,
                });
            }
        }
        slots
    }

    pub fn parse_lead_team(&self, img: &RgbImage, kb: &KnowledgeBase) -> Vec<String> {
        self.parse_lead_team_slots(img, kb)
            .into_iter()
            .map(|s| s.pet_name)
            .collect()
    }

    pub fn parse_action_banners(
        &self,
        img: &RgbImage,
        kb: &KnowledgeBase,
        ts: &str,
    ) -> Vec<BannerEvent> {
        let mut events = Vec::new();
        let raw_enemy = self.read_roi(img, &self.rois.banner_enemy_action, true, false, true);
        if let Some(ev) = parse_banner_text(&raw_enemy, "enemy", kb, ts) {
            events.push(ev);
        }
        let raw_self = self.read_roi(img, &self.rois.banner_self_action, true, false, true);
        if let Some(ev) = parse_banner_text(&raw_self, "self", kb, ts) {
            events.push(ev);
        }
        events
    }

    pub fn parse(&self, img: &RgbImage, kb: &KnowledgeBase) -> BattleState {
        let ts = Local::now().format("%H:%M:%S").to_string();

        // 1. Check LeadSelection marker first (fast check before full HUD OCR)
        let lead_marker = self.read_roi(img, &self.rois.scene_lead_marker, true, false, false);
        let lead_confirm = self.read_roi(img, &self.rois.scene_lead_confirm, false, false, false);
        if lead_marker.contains("倒计时")
            || lead_marker.contains("计时")
            || lead_confirm.contains("确认")
            || lead_confirm.contains("首发")
        {
            let auto_team_slots = self.parse_lead_team_slots(img, kb);
            let auto_team_pets = auto_team_slots
                .iter()
                .map(|s| s.pet_name.clone())
                .collect();
            return BattleState {
                scene: BattleScene::LeadSelection,
                auto_team_pets,
                auto_team_slots,
                frame_size: (img.width(), img.height()),
                timestamp: ts,
                raw_ocr: json!({
                    "scene_lead_marker": lead_marker,
                    "scene_lead_confirm": lead_confirm,
                }),
                ..Default::default()
            };
        }

        // 2. Read top-left & top-right battle HUDs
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
        let self_matched = kb.match_pet(&raw_self_name);

        let self_unit = UnitState {
            raw_name: raw_self_name.clone(),
            name: self_matched.clone().unwrap_or(raw_self_name),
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
        let enemy_hp_pct = parse_hp_percent(&raw_enemy_hp);
        let enemy_matched = kb.match_pet(&raw_enemy_name);

        let enemy_unit = UnitState {
            raw_name: raw_enemy_name.clone(),
            name: enemy_matched.clone().unwrap_or(raw_enemy_name),
            level: parse_level(&raw_enemy_lvl),
            hp_current: None,
            hp_max: None,
            hp_percent: enemy_hp_pct,
            energy: parse_energy(&raw_enemy_en),
            energy_max: Some(10),
        };

        let in_battle = hp_max.is_some()
            || enemy_hp_pct.is_some()
            || (self_matched.is_some() && enemy_matched.is_some());

        if !in_battle {
            return BattleState {
                scene: BattleScene::Overworld,
                frame_size: (img.width(), img.height()),
                timestamp: ts,
                raw_ocr: json!({
                    "self_name": self_unit.raw_name,
                    "enemy_name": enemy_unit.raw_name,
                }),
                ..Default::default()
            };
        }

        // 3. Check gather label / skill cards + action banners
        let gather_text = self.read_roi(img, &self.rois.scene_gather_label, true, false, true);
        let banner_events = self.parse_action_banners(img, kb, &ts);

        let mut self_skills = Vec::new();
        let mut raw_skills_json = Vec::new();
        let mut matched_skill_count = 0usize;
        for sk_cfg in &self.rois.skills {
            let raw_name = self.read_roi(img, &sk_cfg.name, false, false, true);
            let raw_cost = self.read_roi(img, &sk_cfg.cost, true, true, true);
            let raw_pwr = self.read_roi(img, &sk_cfg.power, true, true, false);

            let canonical = kb.match_skill(&raw_name);
            if canonical.is_some() {
                matched_skill_count += 1;
            }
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

        let scene = if gather_text.contains("聚能") || matched_skill_count >= 2 {
            BattleScene::BattleTurnReady
        } else {
            BattleScene::BattleAnimation
        };

        BattleState {
            scene,
            self_unit,
            enemy_unit,
            self_skills,
            enemy_observed_skills: Vec::new(),
            banner_events,
            enemy_revealed_pets: Vec::new(),
            auto_team_pets: Vec::new(),
            auto_team_slots: Vec::new(),
            enemy_defense_on_cd: false,
            frame_size: (img.width(), img.height()),
            timestamp: ts,
            raw_ocr: json!({
                "gather": gather_text,
                "self": {
                    "hp": raw_self_hp,
                    "energy_hud": raw_self_en_hud,
                    "energy_bottom": raw_self_en_bot,
                },
                "enemy": {
                    "hp_pct": raw_enemy_hp,
                    "energy_hud": raw_enemy_en,
                },
                "skills": raw_skills_json,
            }),
        }
    }
}

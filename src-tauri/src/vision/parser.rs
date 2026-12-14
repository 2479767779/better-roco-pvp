use crate::damage::infer_hp_iv_from_max_hp;
use crate::knowledge::KnowledgeBase;
use crate::models::{
    AutoTeamSlot, BannerEvent, BattleScene, BattleState, RoiBoxJson, RoiConfig, SkillSlotState,
    SpeedCompareReading, UnitState,
};
use crate::vision::ocr::{
    crop_norm, parse_energy, parse_energy_pair, parse_hp_pair, parse_hp_percent, parse_level,
    parse_power, parse_speed_range, parse_speed_single, PpOcrEngine,
};
use chrono::Local;
use image::{imageops, RgbImage};
use regex::Regex;
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

pub struct BattleScreenParser {
    pub rois: RoiConfig,
    ocr: PpOcrEngine,
    roi_cache: Mutex<HashMap<String, ([u8; 128], String)>>,
}

fn compute_roi_thumb(crop: &RgbImage) -> [u8; 128] {
    let mut out = [0u8; 128];
    let w = crop.width().max(1);
    let h = crop.height().max(1);
    for gy in 0..8u32 {
        let y = (((gy as f32 + 0.5) * h as f32) / 8.0)
            .floor()
            .clamp(0.0, (h - 1) as f32) as u32;
        for gx in 0..16u32 {
            let x = (((gx as f32 + 0.5) * w as f32) / 16.0)
                .floor()
                .clamp(0.0, (w - 1) as f32) as u32;
            let p = crop.get_pixel(x, y).0;
            let luma = ((299u32 * p[0] as u32 + 587u32 * p[1] as u32 + 114u32 * p[2] as u32)
                / 1000) as u8;
            out[(gy * 16 + gx) as usize] = luma;
        }
    }
    out
}

fn roi_thumbs_match(a: &[u8; 128], b: &[u8; 128]) -> bool {
    let mut sum = 0u32;
    let mut changed_cells = 0u32;
    for i in 0..128 {
        let diff = (a[i] as i32 - b[i] as i32).unsigned_abs();
        sum += diff;
        if diff >= 18 {
            changed_cells += 1;
        }
    }
    let mad = sum as f32 / 128.0;
    mad < 2.0 && changed_cells <= 2
}

/// Fast pixel-color pre-check for the blue/orange split on the LeadSelection screen.
fn is_likely_lead_screen(img: &RgbImage) -> bool {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w < 160 || h < 90 {
        return false;
    }

    let y1 = (h as f32 * 0.15).round() as usize;
    let y2 = (h as f32 * 0.35).round() as usize;

    let mut l_total = 0usize;
    let mut l_blue = 0usize;
    let lx1 = (w as f32 * 0.25).round() as usize;
    let lx2 = (w as f32 * 0.42).round() as usize;
    for y in (y1..y2).step_by(4) {
        for x in (lx1..lx2).step_by(4) {
            let p = img.get_pixel(x as u32, y as u32).0;
            l_total += 1;
            if p[2] as i32 - p[0] as i32 > 35 {
                l_blue += 1;
            }
        }
    }

    let mut r_total = 0usize;
    let mut r_orange = 0usize;
    let rx1 = (w as f32 * 0.58).round() as usize;
    let rx2 = (w as f32 * 0.75).round() as usize;
    for y in (y1..y2).step_by(4) {
        for x in (rx1..rx2).step_by(4) {
            let p = img.get_pixel(x as u32, y as u32).0;
            r_total += 1;
            if (p[0] as i32 - p[2] as i32) > 60 && (p[1] as i32 - p[2] as i32) > 15 {
                r_orange += 1;
            }
        }
    }

    l_total > 0
        && r_total > 0
        && (l_blue as f32 / l_total as f32) > 0.18
        && (r_orange as f32 / r_total as f32) > 0.18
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

/// Counts fainted pet red indicator circles inside the normalized 6-dot HUD bar.
pub fn count_red_dots(img: &RgbImage, box_coords: [f32; 4]) -> u8 {
    let crop = crop_norm(img, box_coords);
    let cw = crop.width() as usize;
    let ch = crop.height() as usize;
    if cw == 0 || ch == 0 {
        return 0;
    }

    let full_w = img.width().max(1) as f32;
    let full_h = img.height().max(1) as f32;
    let min_col = (full_h * 0.0035).round().max(2.0) as usize;
    let min_seg_w = (full_w * 0.004).round().max(4.0) as usize;
    let max_seg_w = (full_w * 0.022).round().max(14.0) as usize;
    let min_area = ((full_w * 0.004) * (full_h * 0.006)).round().max(12.0) as usize;

    let mut col_cnt = vec![0usize; cw];
    for y in 0..ch {
        for x in 0..cw {
            let p = crop.get_pixel(x as u32, y as u32).0;
            let r = p[0] as i32;
            let g = p[1] as i32;
            let b = p[2] as i32;
            if r > 140 && (r - g) > 45 && (r - b) > 45 {
                col_cnt[x] += 1;
            }
        }
    }

    let mut count = 0usize;
    let mut in_seg = false;
    let mut start = 0usize;
    for x in 0..=cw {
        let ok = x < cw && col_cnt[x] >= min_col;
        if ok && !in_seg {
            in_seg = true;
            start = x;
        } else if !ok && in_seg {
            in_seg = false;
            let seg_w = x - start;
            let area: usize = col_cnt[start..x].iter().sum();
            if seg_w >= min_seg_w && area >= min_area {
                let dots = if seg_w > max_seg_w {
                    ((seg_w as f32 / (full_w * 0.012)).round() as usize).clamp(1, 6)
                } else {
                    1
                };
                count += dots;
            }
        }
    }
    count.min(6) as u8
}

/// Detects whether the bottom-right "更换" switch menu is currently open & highlighted.
pub fn detect_switch_menu_open(
    img: &RgbImage,
    btn_switch: [f32; 4],
    btn_skill: [f32; 4],
) -> bool {
    fn stats(crop: &RgbImage) -> (f32, f32) {
        let total = (crop.width() * crop.height()).max(1) as f32;
        let mut luma_sum = 0.0f32;
        let mut white_cnt = 0usize;
        for p in crop.pixels() {
            let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
            luma_sum += (r + g + b) / 3.0;
            if p[0] > 220 && p[1] > 220 && p[2] > 220 {
                white_cnt += 1;
            }
        }
        (luma_sum / total, white_cnt as f32 / total)
    }

    let sw_crop = crop_norm(img, btn_switch);
    let sk_crop = crop_norm(img, btn_skill);
    let (sw_luma, sw_white) = stats(&sw_crop);
    let (sk_luma, sk_white) = stats(&sk_crop);
    sw_luma > sk_luma + 12.0 && sw_white > sk_white + 0.08
}

/// Scans y in [0.10*h, 0.32*h] for battle detail / speed-compare cream popup headers
/// with a dark card body beneath them.
pub fn detect_cream_popup_headers(img: &RgbImage) -> Vec<(u32, u32, u32, u32)> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    if w < 100 || h < 100 {
        return Vec::new();
    }

    let y_start = (h as f32 * 0.10).round() as usize;
    let y_end = ((h as f32 * 0.32).round() as usize).min(h);
    if y_end <= y_start {
        return Vec::new();
    }
    let band_h = y_end - y_start;

    let min_h_col = ((h as f32 * 0.055).round() as usize).max(16);
    let min_h_run = ((h as f32 * 0.045).round() as usize).max(16);
    let min_w = ((w as f32 * 0.18).round() as usize).max(32);

    let mut cream_mask = vec![false; band_h * w];
    let mut col_cnt = vec![0usize; w];
    for dy in 0..band_h {
        let y = (y_start + dy) as u32;
        for x in 0..w {
            let p = img.get_pixel(x as u32, y).0;
            let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
            let is_cream =
                r >= 215 && g >= 210 && b >= 185 && (r - g).abs() <= 25 && (r - b) >= -5 && (r - b) <= 48;
            if is_cream {
                cream_mask[dy * w + x] = true;
                col_cnt[x] += 1;
            }
        }
    }

    let mut cards = Vec::new();
    let mut in_seg = false;
    let mut seg_start = 0usize;
    for x in 0..=w {
        let ok = x < w && col_cnt[x] >= min_h_col;
        if ok && !in_seg {
            in_seg = true;
            seg_start = x;
        } else if !ok && in_seg {
            in_seg = false;
            let seg_w = x - seg_start;
            if seg_w < min_w {
                continue;
            }

            // Find first contiguous vertical run of rows with >35% cream coverage
            let mut run_start: Option<usize> = None;
            let mut run_end: usize = 0;
            for dy in 0..band_h {
                let mut row_hits = 0usize;
                let row_off = dy * w;
                for cx in seg_start..x {
                    if cream_mask[row_off + cx] {
                        row_hits += 1;
                    }
                }
                let cov = row_hits as f32 / seg_w as f32;
                if cov > 0.35 {
                    if run_start.is_none() {
                        run_start = Some(dy);
                    }
                    run_end = dy + 1;
                } else if let Some(rs) = run_start {
                    if run_end - rs >= min_h_run {
                        break;
                    }
                    run_start = None;
                }
            }

            let Some(rs) = run_start else {
                continue;
            };
            if run_end - rs < min_h_run {
                continue;
            }

            let y1 = y_start + rs;
            let y2 = y_start + run_end;
            let by1 = (y2 + ((h as f32 * 0.02).round() as usize)).min(h.saturating_sub(1));
            let by2 = (y2 + ((h as f32 * 0.18).round() as usize)).min(h);
            if by2 <= by1 {
                continue;
            }

            let mut dark_cnt = 0usize;
            let mut body_total = 0usize;
            for by in by1..by2 {
                for bx in seg_start..x {
                    let p = img.get_pixel(bx as u32, by as u32).0;
                    let mean = (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3;
                    if mean < 70 {
                        dark_cnt += 1;
                    }
                    body_total += 1;
                }
            }
            if body_total > 0 && (dark_cnt as f32 / body_total as f32) > 0.45 {
                cards.push((seg_start as u32, y1 as u32, x as u32, y2 as u32));
            }
        }
    }

    cards
}

fn crop_px(img: &RgbImage, x1: i32, y1: i32, x2: i32, y2: i32) -> RgbImage {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w <= 1 || h <= 1 {
        return RgbImage::new(1, 1);
    }
    let cx1 = x1.clamp(0, w - 1) as u32;
    let cy1 = y1.clamp(0, h - 1) as u32;
    let cx2 = x2.clamp(cx1 as i32 + 1, w) as u32;
    let cy2 = y2.clamp(cy1 as i32 + 1, h) as u32;
    imageops::crop_imm(img, cx1, cy1, cx2 - cx1, cy2 - cy1).to_image()
}

fn detect_speed_arrow(crop: &RgbImage) -> Option<String> {
    let mut green_px = 0usize;
    let mut red_px = 0usize;
    for p in crop.pixels() {
        let r = p[0] as i32;
        let g = p[1] as i32;
        let b = p[2] as i32;
        if g > 150 && (g - r) > 40 && (g - b) > 40 {
            green_px += 1;
        } else if r > 160 && (r - g) > 45 && (r - b) > 45 {
            red_px += 1;
        }
    }
    if green_px >= 10 && green_px > red_px {
        Some("up".to_string())
    } else if red_px >= 10 && red_px > green_px {
        Some("down".to_string())
    } else {
        None
    }
}

impl BattleScreenParser {
    pub fn load(roi_path: &Path, models_dir: &Path) -> Result<Self, String> {
        let roi_str = fs::read_to_string(roi_path)
            .map_err(|e| format!("Failed to read ROI config {}: {e}", roi_path.display()))?;
        let rois: RoiConfig = serde_json::from_str(&roi_str)
            .map_err(|e| format!("Invalid ROI JSON: {e}"))?;
        let ocr = PpOcrEngine::load(models_dir)?;
        Ok(Self {
            rois,
            ocr,
            roi_cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn clear_cache(&self) {
        if let Ok(mut guard) = self.roi_cache.lock() {
            guard.clear();
        }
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

    fn read_roi_checked_cached<F>(
        &self,
        cache_key: &str,
        img: &RgbImage,
        cfg: &RoiBoxJson,
        dark_bg: bool,
        numeric: bool,
        use_threshold: bool,
        direct_first: bool,
        validator: F,
    ) -> String
    where
        F: Fn(&str) -> bool,
    {
        let crop = crop_norm(img, cfg.box_coords);
        let thumb = compute_roi_thumb(&crop);
        if let Ok(guard) = self.roi_cache.lock() {
            if let Some((prev_thumb, prev_txt)) = guard.get(cache_key) {
                if roi_thumbs_match(prev_thumb, &thumb) {
                    return prev_txt.clone();
                }
            }
        }
        let text = self.ocr.recognize_checked(
            &crop,
            cfg.angle,
            dark_bg,
            numeric,
            use_threshold,
            direct_first,
            validator,
        );
        if let Ok(mut guard) = self.roi_cache.lock() {
            guard.insert(cache_key.to_string(), (thumb, text.clone()));
        }
        text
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

    pub fn parse_speed_compare_popup(
        &self,
        img: &RgbImage,
    ) -> (bool, Option<SpeedCompareReading>) {
        let cards = detect_cream_popup_headers(img);
        if cards.is_empty() {
            return (false, None);
        }

        for (x1, y1, x2, y2) in cards {
            let cw = (x2 - x1) as f32;
            let title_crop = crop_px(
                img,
                x1 as i32,
                y1 as i32,
                (x1 as f32 + cw * 0.65).round() as i32,
                y2 as i32,
            );
            let title_txt = self.ocr.recognize_checked(
                &title_crop,
                0.0,
                false,
                false,
                false,
                true,
                |s| s.contains("速度") || s.contains("对比"),
            );
            if title_txt.contains("速度") || title_txt.contains("对比") {
                let self_crop = crop_px(
                    img,
                    (x1 as f32 + cw * 0.22).round() as i32,
                    (y2 as f32 + cw * 0.11).round() as i32,
                    (x1 as f32 + cw * 0.76).round() as i32,
                    (y2 as f32 + cw * 0.23).round() as i32,
                );
                let raw_self = self.ocr.recognize_checked(
                    &self_crop,
                    0.0,
                    true,
                    true,
                    true,
                    true,
                    |s| parse_speed_single(s).is_some(),
                );
                let self_speed = parse_speed_single(&raw_self);
                let self_speed_trend = detect_speed_arrow(&self_crop);

                let enemy_crop = crop_px(
                    img,
                    (x1 as f32 + cw * 0.22).round() as i32,
                    (y2 as f32 + cw * 0.38).round() as i32,
                    (x1 as f32 + cw * 0.82).round() as i32,
                    (y2 as f32 + cw * 0.50).round() as i32,
                );
                let raw_enemy = self.ocr.recognize_checked(
                    &enemy_crop,
                    0.0,
                    true,
                    true,
                    true,
                    true,
                    |s| parse_speed_range(s).is_some(),
                );
                let enemy_speed_range = parse_speed_range(&raw_enemy);

                if self_speed.is_some() || enemy_speed_range.is_some() {
                    return (
                        true,
                        Some(SpeedCompareReading {
                            self_speed,
                            enemy_speed_range,
                            self_speed_trend,
                            raw_self,
                            raw_enemy,
                        }),
                    );
                }
            }
        }

        (true, None)
    }

    pub fn parse(&self, img: &RgbImage, kb: &KnowledgeBase) -> BattleState {
        let ts = Local::now().format("%H:%M:%S").to_string();

        // 1. Check LeadSelection only when blue/orange split pre-check triggers
        if is_likely_lead_screen(img) {
            let lead_marker = self.read_roi_checked_cached(
                "scene_lead_marker",
                img,
                &self.rois.scene_lead_marker,
                true,
                false,
                false,
                true,
                |s| s.contains("倒计时") || s.contains("计时"),
            );
            let lead_confirm = self.read_roi_checked_cached(
                "scene_lead_confirm",
                img,
                &self.rois.scene_lead_confirm,
                false,
                false,
                false,
                true,
                |s| s.contains("确认") || s.contains("首发"),
            );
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
        }

        // 2. Read top-left & top-right battle HUDs with per-ROI dirty cache + direct_first fast path
        let raw_self_name = self.read_roi_checked_cached(
            "self_name",
            img,
            &self.rois.self_name,
            false,
            false,
            true,
            true,
            |s| kb.match_pet(s).is_some(),
        );
        let raw_self_lvl = self.read_roi_checked_cached(
            "self_level",
            img,
            &self.rois.self_level,
            true,
            true,
            true,
            true,
            |s| s.chars().any(|c| c.is_ascii_digit()),
        );
        let raw_self_hp = self.read_roi_checked_cached(
            "self_hp",
            img,
            &self.rois.self_hp,
            true,
            true,
            true,
            true,
            |s| parse_hp_pair(s).1.is_some(),
        );
        let raw_self_en_hud = self.read_roi_checked_cached(
            "self_energy_hud",
            img,
            &self.rois.self_energy_hud,
            true,
            true,
            true,
            true,
            |s| parse_energy(s).is_some(),
        );

        let (hp_cur, hp_max) = parse_hp_pair(&raw_self_hp);
        let en_hud = parse_energy(&raw_self_en_hud);
        let mut raw_self_en_bot = String::new();
        let (energy, energy_max) = if en_hud.is_some() {
            (en_hud, Some(10))
        } else {
            raw_self_en_bot = self.read_roi_checked_cached(
                "self_energy_bottom",
                img,
                &self.rois.self_energy_bottom,
                true,
                true,
                true,
                true,
                |s| parse_energy(s).is_some(),
            );
            let (en_bot, en_max) = parse_energy_pair(&raw_self_en_bot);
            (en_bot, Some(en_max.unwrap_or(10)))
        };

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
            energy_max,
        };

        let raw_enemy_name = self.read_roi_checked_cached(
            "enemy_name",
            img,
            &self.rois.enemy_name,
            false,
            false,
            true,
            true,
            |s| kb.match_pet(s).is_some(),
        );
        let raw_enemy_lvl = self.read_roi_checked_cached(
            "enemy_level",
            img,
            &self.rois.enemy_level,
            true,
            true,
            true,
            true,
            |s| s.chars().any(|c| c.is_ascii_digit()),
        );
        let raw_enemy_hp = self.read_roi_checked_cached(
            "enemy_hp_pct",
            img,
            &self.rois.enemy_hp_pct,
            true,
            true,
            true,
            true,
            |s| parse_hp_percent(s).is_some(),
        );
        let raw_enemy_en = self.read_roi_checked_cached(
            "enemy_energy_hud",
            img,
            &self.rois.enemy_energy_hud,
            true,
            true,
            true,
            true,
            |s| parse_energy(s).is_some(),
        );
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

        let self_hud_present = hp_max.is_some() || self_matched.is_some();
        let enemy_hud_present = enemy_hp_pct.is_some() || enemy_matched.is_some();
        let mut in_battle = hp_max.is_some()
            || enemy_hp_pct.is_some()
            || (self_matched.is_some() && enemy_matched.is_some());

        let (detail_popup_open, speed_compare) = if in_battle || self_hud_present || enemy_hud_present {
            self.parse_speed_compare_popup(img)
        } else {
            (false, None)
        };
        if !in_battle && speed_compare.is_some() {
            in_battle = true;
        }

        if !in_battle {
            // Fallback LeadSelection check in case palette changes from blue/orange split
            let lead_marker = self.read_roi_checked_cached(
                "scene_lead_marker",
                img,
                &self.rois.scene_lead_marker,
                true,
                false,
                false,
                true,
                |s| s.contains("倒计时") || s.contains("计时"),
            );
            let lead_confirm = self.read_roi_checked_cached(
                "scene_lead_confirm",
                img,
                &self.rois.scene_lead_confirm,
                false,
                false,
                false,
                true,
                |s| s.contains("确认") || s.contains("首发"),
            );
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

        let self_fainted_count = if self_hud_present {
            count_red_dots(img, self.rois.self_team_dots.box_coords)
        } else {
            0
        };
        let enemy_fainted_count = if enemy_hud_present {
            count_red_dots(img, self.rois.enemy_team_dots.box_coords)
        } else {
            0
        };
        let switch_menu_open = detect_switch_menu_open(
            img,
            self.rois.btn_switch.box_coords,
            self.rois.btn_skill.box_coords,
        );

        let mut gather_text = String::new();
        let mut self_skills = Vec::new();
        let mut raw_skills_json = Vec::new();

        let scene = if self_unit.hp_current == Some(0) {
            BattleScene::ForcedSwitch
        } else if enemy_unit.hp_percent == Some(0.0) {
            BattleScene::EnemyFainted
        } else if switch_menu_open {
            BattleScene::SwitchMenu
        } else if detail_popup_open {
            BattleScene::BattleAnimation
        } else {
            gather_text = self.read_roi_checked_cached(
                "scene_gather_label",
                img,
                &self.rois.scene_gather_label,
                true,
                false,
                true,
                true,
                |s| s.contains("聚能"),
            );
            let mut matched_skill_count = 0usize;
            for sk_cfg in &self.rois.skills {
                let name_direct = sk_cfg.name.angle.abs() < 0.1;
                let cost_direct = sk_cfg.cost.angle.abs() < 0.1;
                let pwr_direct = sk_cfg.power.angle.abs() < 0.1;
                let name_key = format!("sk{}_name", sk_cfg.slot);
                let raw_name = self.read_roi_checked_cached(
                    &name_key,
                    img,
                    &sk_cfg.name,
                    false,
                    false,
                    true,
                    name_direct,
                    |s| kb.match_skill(s).is_some(),
                );
                let canonical = kb.match_skill(&raw_name);
                if canonical.is_some() {
                    matched_skill_count += 1;
                }

                let cost_key = format!("sk{}_cost", sk_cfg.slot);
                let raw_cost = self.read_roi_checked_cached(
                    &cost_key,
                    img,
                    &sk_cfg.cost,
                    true,
                    true,
                    true,
                    cost_direct,
                    |s| parse_energy(s).is_some(),
                );
                let mut cost = parse_energy(&raw_cost);

                let skip_power_ocr = canonical
                    .as_deref()
                    .and_then(|c| kb.get_skill(c))
                    .is_some_and(|sk_obj| {
                        matches!(sk_obj.category.as_str(), "防御" | "状态")
                            && sk_obj.power.is_none()
                    });

                let (raw_pwr, mut live_power) = if skip_power_ocr {
                    (String::from("--"), None)
                } else {
                    let pwr_key = format!("sk{}_power", sk_cfg.slot);
                    let raw = self.read_roi_checked_cached(
                        &pwr_key,
                        img,
                        &sk_cfg.power,
                        true,
                        true,
                        false,
                        pwr_direct,
                        |s| parse_power(s).is_some() || s.contains("--"),
                    );
                    let pwr = parse_power(&raw);
                    (raw, pwr)
                };

                if let Some(canon) = &canonical {
                    if let Some(sk_obj) = kb.get_skill(canon) {
                        if cost.is_none() {
                            cost = Some(sk_obj.cost);
                        }
                        if matches!(sk_obj.category.as_str(), "防御" | "状态")
                            && sk_obj.power.is_none()
                        {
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

            if gather_text.contains("聚能") || matched_skill_count >= 2 {
                BattleScene::BattleTurnReady
            } else {
                BattleScene::BattleAnimation
            }
        };

        // Only run the wide action-banner OCRs during actual BattleAnimation frames
        let banner_events = if scene == BattleScene::BattleAnimation && !detail_popup_open {
            self.parse_action_banners(img, kb, &ts)
        } else {
            Vec::new()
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
            speed_compare,
            self_exact_speed: None,
            enemy_exact_speed_range: None,
            self_fainted_count,
            enemy_fainted_count,
            self_fainted_pets: Vec::new(),
            enemy_fainted_pets: Vec::new(),
            frame_size: (img.width(), img.height()),
            timestamp: ts,
            raw_ocr: json!({
                "gather": gather_text,
                "detail_popup_open": detail_popup_open,
                "switch_menu_open": switch_menu_open,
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

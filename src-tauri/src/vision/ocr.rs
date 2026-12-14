use image::{imageops::FilterType, GenericImage, GrayImage, Luma, Rgb, RgbImage};
use imageproc::geometric_transformations::{rotate_about_center, Interpolation};
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use regex::Regex;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static ORT_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

fn shared_ort_env(models_dir: &Path) -> Result<&'static Environment, String> {
    let res = ORT_ENV.get_or_init(|| {
        let dll_path = models_dir.join("onnxruntime.dll");
        if dll_path.exists() {
            ort::init_from(dll_path.to_string_lossy().as_ref())
                .map_err(|e| format!("ort init_from failed: {e}"))?
                .build()
                .map_err(|e| format!("ort env build failed: {e}"))
        } else {
            ort::init()
                .build()
                .map_err(|e| format!("ort env build failed: {e}"))
        }
    });
    match res {
        Ok(env) => Ok(env),
        Err(e) => Err(e.clone()),
    }
}

pub struct PpOcrEngine {
    det_session: Option<Mutex<Session>>,
    rec_session: Mutex<Session>,
    keys: Vec<String>,
}

impl PpOcrEngine {
    pub fn load(models_dir: &Path) -> Result<Self, String> {
        let env = shared_ort_env(models_dir)?;

        let keys_raw = fs::read_to_string(models_dir.join("ppocr_keys.txt"))
            .map_err(|e| format!("Failed to read ppocr_keys.txt: {e}"))?;
        let mut keys = Vec::with_capacity(6630);
        keys.push("blank".to_string());
        for line in keys_raw.lines() {
            keys.push(line.trim_end_matches('\r').to_string());
        }
        keys.push(" ".to_string());

        let rec_path = models_dir.join("ch_PP-OCRv4_rec_infer.onnx");
        let rec_session = Session::builder(env)
            .map_err(|e| format!("Session builder error: {e}"))?
            .with_intra_threads(4)
            .map_err(|e| format!("Thread config error: {e}"))?
            .commit_from_file(&rec_path)
            .map_err(|e| format!("Failed to load {}: {e}", rec_path.display()))?;

        let det_path = models_dir.join("ch_PP-OCRv4_det_infer.onnx");
        let det_session = if det_path.exists() {
            Session::builder(env)
                .ok()
                .and_then(|b| b.with_intra_threads(4).ok())
                .and_then(|mut b| b.commit_from_file(&det_path).ok())
                .map(Mutex::new)
        } else {
            None
        };

        Ok(Self {
            det_session,
            rec_session: Mutex::new(rec_session),
            keys,
        })
    }

    pub fn recognize(
        &self,
        crop: &RgbImage,
        angle: f32,
        dark_bg: bool,
        numeric: bool,
        use_threshold: bool,
    ) -> String {
        self.recognize_checked(crop, angle, dark_bg, numeric, use_threshold, false, |_| true)
    }

    pub fn recognize_checked<F>(
        &self,
        crop: &RgbImage,
        angle: f32,
        dark_bg: bool,
        numeric: bool,
        use_threshold: bool,
        direct_first: bool,
        validator: F,
    ) -> String
    where
        F: Fn(&str) -> bool,
    {
        if crop.width() == 0 || crop.height() == 0 {
            return String::new();
        }

        let work = rotate_rgb(crop, angle);
        let raw_w = work.width().max(1) as f32;
        let raw_h = work.height().max(1) as f32;
        let rotated = angle.abs() >= 0.1;
        let target_h_goal = if rotated { 128.0 } else { 64.0 };
        let max_scale = if rotated { 4.0 } else { 3.5 };
        let min_scale = if rotated { 1.5 } else { 1.0 };
        let mut scale = (target_h_goal / raw_h).clamp(min_scale, max_scale);
        if raw_w * scale > 640.0 {
            scale = (640.0 / raw_w).max(1.0);
        }
        if raw_h * scale > 180.0 {
            scale = (180.0 / raw_h).max(1.0);
        }
        let target_w = ((raw_w * scale).round() as u32).clamp(16, 640);
        let target_h = ((raw_h * scale).round() as u32).clamp(16, 180);
        let up_raw = if target_w == work.width() && target_h == work.height() {
            work
        } else {
            let filter = if rotated {
                FilterType::CatmullRom
            } else {
                FilterType::Triangle
            };
            image::imageops::resize(&work, target_w, target_h, filter)
        };

        let mut first_non_empty = String::new();
        let mut first_accepted = String::new();
        let mut try_candidate = |cand: &RgbImage| -> Option<String> {
            let Ok(txt) = self.run_rec(cand) else {
                return None;
            };
            let trimmed = txt.trim().to_string();
            if trimmed.is_empty() {
                return None;
            }
            if first_non_empty.is_empty() {
                first_non_empty = trimmed.clone();
            }
            let numeric_ok = if numeric {
                trimmed.chars().any(|c| c.is_ascii_digit()) || trimmed.contains("--")
            } else {
                true
            };
            if numeric_ok {
                if first_accepted.is_empty() {
                    first_accepted = trimmed.clone();
                }
                if validator(&trimmed) {
                    return Some(trimmed);
                }
            }
            None
        };

        let thr_img = if dark_bg && use_threshold {
            Some(threshold_white_text(&up_raw, 165))
        } else {
            None
        };

        if direct_first && angle.abs() < 0.1 {
            if let Some(hit) = try_candidate(&up_raw) {
                return hit;
            }
            if let Some(thr) = &thr_img {
                if let Some(hit) = try_candidate(thr) {
                    return hit;
                }
            }
        }

        let up_pad = pad_replicate(&up_raw, 18);
        if let Some(det_crop) = self.detect_tight_crop(&up_pad) {
            if let Some(hit) = try_candidate(&det_crop) {
                return hit;
            }
        }

        if !(direct_first && angle.abs() < 0.1) {
            if let Some(hit) = try_candidate(&up_raw) {
                return hit;
            }
        }

        if let Some(thr) = &thr_img {
            let thr_pad = pad_constant(thr, 18, Rgb([255, 255, 255]));
            if let Some(det_thr) = self.detect_tight_crop(&thr_pad) {
                if let Some(hit) = try_candidate(&det_thr) {
                    return hit;
                }
            }
            if !(direct_first && angle.abs() < 0.1) {
                if let Some(hit) = try_candidate(thr) {
                    return hit;
                }
            }
        }

        if !first_accepted.is_empty() {
            first_accepted
        } else {
            first_non_empty
        }
    }

    fn detect_tight_crop(&self, img: &RgbImage) -> Option<RgbImage> {
        let det_mtx = self.det_session.as_ref()?;
        let w = img.width();
        let h = img.height();
        let rw = ((w + 31) / 32 * 32).max(32);
        let rh = ((h + 31) / 32 * 32).max(32);
        let resized = image::imageops::resize(img, rw, rh, FilterType::Triangle);

        let plane = (rh * rw) as usize;
        let mut data = vec![0.0f32; 3 * plane];
        for y in 0..rh as usize {
            for x in 0..rw as usize {
                let p = resized.get_pixel(x as u32, y as u32).0;
                let idx = y * rw as usize + x;
                // BGR order normalized with (v/255 - 0.5) / 0.5
                data[idx] = (p[2] as f32 / 255.0 - 0.5) / 0.5;
                data[plane + idx] = (p[1] as f32 / 255.0 - 0.5) / 0.5;
                data[2 * plane + idx] = (p[0] as f32 / 255.0 - 0.5) / 0.5;
            }
        }

        let tensor = Tensor::from_array(([1usize, 3, rh as usize, rw as usize], data)).ok()?;
        let mut sess = det_mtx.lock().ok()?;
        let outputs = sess.run(ort::inputs![tensor]).ok()?;
        let (shape, raw) = outputs[0].try_extract_tensor::<f32>().ok()?;
        if shape.len() < 4 {
            return None;
        }
        let mh = shape[2] as usize;
        let mw = shape[3] as usize;

        let mut min_x = mw;
        let mut min_y = mh;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut count = 0usize;
        for y in 0..mh {
            for x in 0..mw {
                if raw[y * mw + x] > 0.3 {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    count += 1;
                }
            }
        }

        if count < 4 || max_x <= min_x || max_y <= min_y {
            return None;
        }

        let sx = w as f32 / mw as f32;
        let sy = h as f32 / mh as f32;
        let box_w = ((max_x - min_x + 1) as f32) * sx;
        let box_h = ((max_y - min_y + 1) as f32) * sy;
        let pad_x = (box_w * 0.18).max(14.0);
        let pad_y = (box_h * 0.32).max(12.0);

        let x1 = ((min_x as f32 * sx) - pad_x).max(0.0) as u32;
        let y1 = ((min_y as f32 * sy) - pad_y).max(0.0) as u32;
        let x2 = (((max_x + 1) as f32 * sx) + pad_x).min(w as f32) as u32;
        let y2 = (((max_y + 1) as f32 * sy) + pad_y).min(h as f32) as u32;
        if x2 <= x1 + 4 || y2 <= y1 + 4 {
            return None;
        }
        Some(image::imageops::crop_imm(img, x1, y1, x2 - x1, y2 - y1).to_image())
    }

    fn run_rec(&self, img: &RgbImage) -> Result<String, String> {
        let img_h = 48u32;
        let h = img.height().max(1) as f32;
        let w = img.width().max(1) as f32;
        let ratio = w / h;
        let resized_w = (img_h as f32 * ratio).ceil().max(1.0) as u32;
        let img_w = resized_w.max(320);

        let resized = image::imageops::resize(img, resized_w, img_h, FilterType::CatmullRom);
        let plane = (img_h * img_w) as usize;
        let mut data = vec![0.0f32; 3 * plane];
        for y in 0..img_h as usize {
            for x in 0..resized_w as usize {
                let p = resized.get_pixel(x as u32, y as u32).0;
                let idx = y * img_w as usize + x;
                // Match PaddleOCR / RapidOCR: BGR + (v/255 - 0.5) / 0.5
                data[idx] = (p[2] as f32 / 255.0 - 0.5) / 0.5;
                data[plane + idx] = (p[1] as f32 / 255.0 - 0.5) / 0.5;
                data[2 * plane + idx] = (p[0] as f32 / 255.0 - 0.5) / 0.5;
            }
        }

        let tensor = Tensor::from_array(([1usize, 3, img_h as usize, img_w as usize], data))
            .map_err(|e| format!("Tensor error: {e}"))?;
        let mut sess = self
            .rec_session
            .lock()
            .map_err(|_| "Rec session lock poisoned".to_string())?;
        let outputs = sess
            .run(ort::inputs![tensor])
            .map_err(|e| format!("Rec inference error: {e}"))?;
        let (shape, preds) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Output extract error: {e}"))?;

        if shape.len() != 3 {
            return Err(format!("Unexpected rec output shape: {shape:?}"));
        }
        let steps = shape[1] as usize;
        let num_classes = shape[2] as usize;

        let mut out = String::new();
        let mut prev_idx = 0usize;
        for t in 0..steps {
            let row_offset = t * num_classes;
            let mut best_idx = 0usize;
            let mut best_val = f32::NEG_INFINITY;
            for c in 0..num_classes {
                let v = preds[row_offset + c];
                if v > best_val {
                    best_val = v;
                    best_idx = c;
                }
            }
            if best_idx != 0 && best_idx != prev_idx {
                if let Some(ch) = self.keys.get(best_idx) {
                    out.push_str(ch);
                }
            }
            prev_idx = best_idx;
        }
        Ok(out)
    }
}

pub fn crop_norm(img: &RgbImage, box_coords: [f32; 4]) -> RgbImage {
    let w = img.width() as f32;
    let h = img.height() as f32;
    let x1 = (box_coords[0] * w).round().clamp(0.0, (w - 1.0).max(0.0)) as u32;
    let y1 = (box_coords[1] * h).round().clamp(0.0, (h - 1.0).max(0.0)) as u32;
    let x2 = (box_coords[2] * w)
        .round()
        .clamp((x1 + 1) as f32, w.max(1.0)) as u32;
    let y2 = (box_coords[3] * h)
        .round()
        .clamp((y1 + 1) as f32, h.max(1.0)) as u32;
    image::imageops::crop_imm(img, x1, y1, x2 - x1, y2 - y1).to_image()
}

fn rotate_rgb(img: &RgbImage, angle_deg: f32) -> RgbImage {
    if angle_deg.abs() < 0.1 {
        return img.clone();
    }
    // imageproc::rotate_about_center rotates clockwise for positive theta;
    // OpenCV getRotationMatrix2D uses positive = counter-clockwise, so negate angle_deg.
    let rad = (-angle_deg).to_radians();
    let default_px = *img.get_pixel(0, 0);
    rotate_about_center(img, rad, Interpolation::Bilinear, default_px)
}

fn pad_replicate(img: &RgbImage, pad: u32) -> RgbImage {
    let nw = img.width() + pad * 2;
    let nh = img.height() + pad * 2;
    let mut out = RgbImage::new(nw, nh);
    let _ = out.copy_from(img, pad, pad);
    for y in 0..nh {
        let sy = y.saturating_sub(pad).min(img.height() - 1);
        for x in 0..nw {
            if x >= pad && x < pad + img.width() && y >= pad && y < pad + img.height() {
                continue;
            }
            let sx = x.saturating_sub(pad).min(img.width() - 1);
            out.put_pixel(x, y, *img.get_pixel(sx, sy));
        }
    }
    out
}

fn pad_constant(img: &RgbImage, pad: u32, color: Rgb<u8>) -> RgbImage {
    let nw = img.width() + pad * 2;
    let nh = img.height() + pad * 2;
    let mut out = RgbImage::from_pixel(nw, nh, color);
    let _ = out.copy_from(img, pad, pad);
    out
}

fn threshold_white_text(img: &RgbImage, thresh: u8) -> RgbImage {
    let mut gray = GrayImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        let luma = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) as u8;
        let v = if luma > thresh { 0 } else { 255 };
        gray.put_pixel(x, y, Luma([v]));
    }
    let mut out = RgbImage::new(img.width(), img.height());
    for (x, y, p) in gray.enumerate_pixels() {
        let v = p.0[0];
        out.put_pixel(x, y, Rgb([v, v, v]));
    }
    out
}

pub fn parse_hp_pair(text: &str) -> (Option<i32>, Option<i32>) {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    // 1. Explicit slash separator handles 0/403 and 5/352
    let slash_re = Regex::new(r"(\d{1,4})[/|\\](\d{2,4})").unwrap();
    if let Some(cap) = slash_re.captures(&compact) {
        if let (Ok(cur), Ok(max)) = (cap[1].parse::<i32>(), cap[2].parse::<i32>()) {
            if cur <= max && max >= 20 {
                return (Some(cur), Some(max));
            }
        }
    }
    // 2. OCR sometimes misreads '/' as 'l' or 'I' or '1'
    let li_re = Regex::new(r"(\d{1,4})[lI](\d{2,4})").unwrap();
    if let Some(cap) = li_re.captures(&compact) {
        if let (Ok(cur), Ok(max)) = (cap[1].parse::<i32>(), cap[2].parse::<i32>()) {
            if cur <= max && max >= 50 {
                return (Some(cur), Some(max));
            }
        }
    }
    let one_re = Regex::new(r"(\d{2,4})1(\d{2,4})").unwrap();
    if let Some(cap) = one_re.captures(&compact) {
        if let (Ok(cur), Ok(max)) = (cap[1].parse::<i32>(), cap[2].parse::<i32>()) {
            if cur <= max && max >= 50 {
                return (Some(cur), Some(max));
            }
        }
    }
    let num_re = Regex::new(r"\d{1,4}").unwrap();
    let nums: Vec<i32> = num_re
        .find_iter(&compact)
        .filter_map(|m| m.as_str().parse().ok())
        .collect();
    if nums.len() >= 2 && nums[1] >= 50 && nums[0] <= nums[1] {
        (Some(nums[0]), Some(nums[1]))
    } else {
        (None, None)
    }
}

pub fn parse_hp_percent(text: &str) -> Option<f64> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.eq_ignore_ascii_case("o%") {
        return Some(0.0);
    }
    let re = Regex::new(r"(\d{1,3}(?:\.\d+)?)%?").unwrap();
    let cap = re.captures(&compact)?;
    let val: f64 = cap[1].parse().ok()?;
    if (0.0..=100.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}

pub fn parse_level(text: &str) -> i32 {
    let re = Regex::new(r"(\d{1,3})").unwrap();
    if let Some(cap) = re.captures(text) {
        if let Ok(lvl) = cap[1].parse::<i32>() {
            if (1..=120).contains(&lvl) {
                return lvl;
            }
        }
    }
    60
}

pub fn parse_energy(text: &str) -> Option<i32> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let re = Regex::new(r"(\d{1,2})").unwrap();
    let cap = re.captures(&compact)?;
    let val: i32 = cap[1].parse().ok()?;
    if (0..=20).contains(&val) {
        Some(val)
    } else {
        None
    }
}

pub fn parse_energy_pair(text: &str) -> (Option<i32>, Option<i32>) {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let re = Regex::new(r"(\d{1,2})[/|\\](\d{1,2})").unwrap();
    if let Some(cap) = re.captures(&compact) {
        return (cap[1].parse().ok(), cap[2].parse().ok());
    }
    let val = parse_energy(text);
    (val, val.map(|_| 10))
}

pub fn parse_power(text: &str) -> Option<i32> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains("--") || trimmed == "-" {
        return None;
    }
    let re = Regex::new(r"(\d{2,4})").unwrap();
    re.captures(trimmed).and_then(|c| c[1].parse().ok())
}

pub fn parse_speed_single(text: &str) -> Option<i32> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let re = Regex::new(r"(\d{2,3})").unwrap();
    let val: i32 = re.captures(&compact)?[1].parse().ok()?;
    if (40..=999).contains(&val) {
        Some(val)
    } else {
        None
    }
}

pub fn parse_speed_range(text: &str) -> Option<(i32, i32)> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let re = Regex::new(r"(\d{2,3})[~\-—–～至到]+(\d{2,3})").unwrap();
    if let Some(cap) = re.captures(&compact) {
        if let (Ok(lo), Ok(hi)) = (cap[1].parse::<i32>(), cap[2].parse::<i32>()) {
            if (40..=999).contains(&lo) && (40..=999).contains(&hi) && lo <= hi {
                return Some((lo, hi));
            }
        }
    }
    parse_speed_single(text).map(|v| (v, v))
}

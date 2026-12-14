use image::RgbImage;

const FULL_THUMB_LEN: usize = 32 * 18;
const HUD_THUMB_LEN: usize = 16 * 8;
const HUD_ROIS: [[f32; 4]; 5] = [
    [0.04, 0.03, 0.17, 0.12], // self HUD
    [0.84, 0.03, 0.99, 0.12], // enemy HUD
    [0.12, 0.28, 0.27, 0.84], // self skills / switch menu
    [0.05, 0.13, 0.95, 0.20], // action banner strip
    [0.25, 0.12, 0.94, 0.55], // popup / speed-compare region
];

fn sample_luma_grid<const GW: usize, const GH: usize>(
    img: &RgbImage,
    box_coords: [f32; 4],
) -> Vec<u8> {
    let w = img.width().max(1);
    let h = img.height().max(1);
    let x1 = (box_coords[0] * w as f32).round().clamp(0.0, (w - 1) as f32);
    let y1 = (box_coords[1] * h as f32).round().clamp(0.0, (h - 1) as f32);
    let x2 = (box_coords[2] * w as f32).round().clamp(x1 + 1.0, w as f32);
    let y2 = (box_coords[3] * h as f32).round().clamp(y1 + 1.0, h as f32);
    let cw = x2 - x1;
    let ch = y2 - y1;

    let mut out = Vec::with_capacity(GW * GH);
    for gy in 0..GH {
        let py = (y1 + ((gy as f32 + 0.5) * ch) / GH as f32)
            .floor()
            .clamp(0.0, (h - 1) as f32) as u32;
        for gx in 0..GW {
            let px = (x1 + ((gx as f32 + 0.5) * cw) / GW as f32)
                .floor()
                .clamp(0.0, (w - 1) as f32) as u32;
            let p = img.get_pixel(px, py).0;
            let luma =
                ((299u32 * p[0] as u32 + 587u32 * p[1] as u32 + 114u32 * p[2] as u32) / 1000) as u8;
            out.push(luma);
        }
    }
    out
}

fn calc_mad(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return f32::MAX;
    }
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64)
        .sum();
    sum as f32 / a.len() as f32
}

/// Zero-copy lightweight frame & HUD change gate (32x18 full-frame + 5x 16x8 HUD grids).
#[derive(Debug, Default)]
pub struct FrameStabilityGate {
    prev_full: Option<Vec<u8>>,
    prev_huds: Option<Vec<Vec<u8>>>,
    threshold: f32,
}

impl FrameStabilityGate {
    pub fn new(threshold: f32) -> Self {
        Self {
            prev_full: None,
            prev_huds: None,
            threshold,
        }
    }

    pub fn should_process(&mut self, img: &RgbImage) -> bool {
        let full = sample_luma_grid::<32, 18>(img, [0.0, 0.0, 1.0, 1.0]);
        let huds: Vec<Vec<u8>> = HUD_ROIS
            .iter()
            .map(|r| sample_luma_grid::<16, 8>(img, *r))
            .collect();

        let full_changed = match &self.prev_full {
            None => true,
            Some(prev) if prev.len() != FULL_THUMB_LEN => true,
            Some(prev) => calc_mad(prev, &full) >= self.threshold,
        };

        let hud_changed = match &self.prev_huds {
            None => true,
            Some(prev_list) if prev_list.len() != huds.len() => true,
            Some(prev_list) => prev_list
                .iter()
                .zip(huds.iter())
                .any(|(p, c)| c.len() == HUD_THUMB_LEN && calc_mad(p, c) >= 1.2),
        };

        let changed = full_changed || hud_changed;
        if changed {
            self.prev_full = Some(full);
            self.prev_huds = Some(huds);
        }
        changed
    }

    pub fn reset(&mut self) {
        self.prev_full = None;
        self.prev_huds = None;
    }
}

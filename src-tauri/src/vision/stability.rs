use image::{imageops::FilterType, DynamicImage, RgbImage};

/// BetterGI-inspired lightweight frame change gate (64x36 luma MAD) to skip idle OCR ticks.
#[derive(Debug, Default)]
pub struct FrameStabilityGate {
    prev_thumb: Option<Vec<u8>>,
    threshold: f32,
}

impl FrameStabilityGate {
    pub fn new(threshold: f32) -> Self {
        Self {
            prev_thumb: None,
            threshold,
        }
    }

    pub fn should_process(&mut self, img: &RgbImage) -> bool {
        let thumb = DynamicImage::ImageRgb8(img.clone())
            .resize_exact(64, 36, FilterType::Nearest)
            .to_luma8()
            .into_raw();

        let changed = match &self.prev_thumb {
            None => true,
            Some(prev) if prev.len() != thumb.len() => true,
            Some(prev) => {
                let sum: u64 = prev
                    .iter()
                    .zip(thumb.iter())
                    .map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs() as u64)
                    .sum();
                let mad = sum as f32 / thumb.len() as f32;
                mad >= self.threshold
            }
        };

        if changed {
            self.prev_thumb = Some(thumb);
        }
        changed
    }

    pub fn reset(&mut self) {
        self.prev_thumb = None;
    }
}

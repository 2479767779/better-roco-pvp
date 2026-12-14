use crate::data::{resolve_data_dir, SimDatabase};
use crate::engine::SimConfig;
use crate::mcts::LeafEvaluator;
use crate::state::{BattleState, Side, NUM_ACTIONS, OBS_DIM};
use serde::Deserialize;
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct NetJson {
    obs_dim: usize,
    hidden1: usize,
    hidden2: usize,
    num_actions: usize,
    w1: Vec<Vec<f32>>,
    b1: Vec<f32>,
    w2: Vec<Vec<f32>>,
    b2: Vec<f32>,
    wp: Vec<Vec<f32>>,
    bp: Vec<f32>,
    wv: Vec<Vec<f32>>,
    bv: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct PolicyValueNet {
    pub obs_dim: usize,
    pub hidden1: usize,
    pub hidden2: usize,
    pub num_actions: usize,
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
    wp: Vec<f32>,
    bp: Vec<f32>,
    wv: Vec<f32>,
    bv: Vec<f32>,
}

fn flatten_matrix(rows: Vec<Vec<f32>>, expected_r: usize, expected_c: usize, name: &str) -> Result<Vec<f32>, String> {
    if rows.len() != expected_r {
        return Err(format!("{name}: expected {expected_r} rows, got {}", rows.len()));
    }
    let mut out = Vec::with_capacity(expected_r * expected_c);
    for (i, r) in rows.into_iter().enumerate() {
        if r.len() != expected_c {
            return Err(format!("{name}[{i}]: expected {expected_c} cols, got {}", r.len()));
        }
        out.extend(r);
    }
    Ok(out)
}

impl PolicyValueNet {
    pub fn load_default() -> Result<Self, String> {
        let p = resolve_data_dir()
            .join("models")
            .join("pvp_policy_value.json");
        Self::from_file(&p)
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("Failed to read model {}: {e}", path.display()))?;
        let parsed: NetJson = serde_json::from_str(&raw)
            .map_err(|e| format!("Invalid model JSON {}: {e}", path.display()))?;
        if parsed.obs_dim != OBS_DIM {
            return Err(format!(
                "Model obs_dim {} != simulator OBS_DIM {}",
                parsed.obs_dim, OBS_DIM
            ));
        }
        if parsed.num_actions != NUM_ACTIONS {
            return Err(format!(
                "Model num_actions {} != simulator NUM_ACTIONS {}",
                parsed.num_actions, NUM_ACTIONS
            ));
        }
        let w1 = flatten_matrix(parsed.w1, parsed.hidden1, parsed.obs_dim, "w1")?;
        let w2 = flatten_matrix(parsed.w2, parsed.hidden2, parsed.hidden1, "w2")?;
        let wp = flatten_matrix(parsed.wp, parsed.num_actions, parsed.hidden2, "wp")?;
        let wv = flatten_matrix(parsed.wv, 1, parsed.hidden2, "wv")?;

        Ok(Self {
            obs_dim: parsed.obs_dim,
            hidden1: parsed.hidden1,
            hidden2: parsed.hidden2,
            num_actions: parsed.num_actions,
            w1,
            b1: parsed.b1,
            w2,
            b2: parsed.b2,
            wp,
            bp: parsed.bp,
            wv,
            bv: parsed.bv,
        })
    }

    pub fn forward(&self, obs: &[f32]) -> ([f32; NUM_ACTIONS], f32) {
        let mut h1 = vec![0.0_f32; self.hidden1];
        for r in 0..self.hidden1 {
            let row = &self.w1[r * self.obs_dim..(r + 1) * self.obs_dim];
            let mut acc = self.b1[r];
            for c in 0..self.obs_dim {
                acc += row[c] * obs[c];
            }
            h1[r] = acc.max(0.0);
        }

        let mut h2 = vec![0.0_f32; self.hidden2];
        for r in 0..self.hidden2 {
            let row = &self.w2[r * self.hidden1..(r + 1) * self.hidden1];
            let mut acc = self.b2[r];
            for c in 0..self.hidden1 {
                acc += row[c] * h1[c];
            }
            h2[r] = acc.max(0.0);
        }

        let mut logits = [0.0_f32; NUM_ACTIONS];
        for r in 0..NUM_ACTIONS {
            let row = &self.wp[r * self.hidden2..(r + 1) * self.hidden2];
            let mut acc = self.bp[r];
            for c in 0..self.hidden2 {
                acc += row[c] * h2[c];
            }
            logits[r] = acc;
        }

        let mut v_raw = self.bv[0];
        for c in 0..self.hidden2 {
            v_raw += self.wv[c] * h2[c];
        }
        (logits, v_raw.tanh())
    }
}

impl LeafEvaluator for PolicyValueNet {
    fn evaluate(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        _cfg: &SimConfig,
    ) -> ([f32; NUM_ACTIONS], f32) {
        let obs = state.observe(side, db);
        let feat = obs.to_feature_vec();
        let (logits, value) = self.forward(&feat);

        let mut max_l = f32::NEG_INFINITY;
        for i in 0..NUM_ACTIONS {
            if obs.legal_actions[i] && logits[i] > max_l {
                max_l = logits[i];
            }
        }
        let mut priors = [0.0_f32; NUM_ACTIONS];
        let mut sum = 0.0_f32;
        if max_l.is_finite() {
            for i in 0..NUM_ACTIONS {
                if obs.legal_actions[i] {
                    let e = (logits[i] - max_l).clamp(-40.0, 40.0).exp();
                    priors[i] = e;
                    sum += e;
                }
            }
        }
        if sum > 0.0 {
            for p in &mut priors {
                *p /= sum;
            }
        } else {
            let cnt = obs.legal_actions.iter().filter(|&&v| v).count().max(1) as f32;
            for i in 0..NUM_ACTIONS {
                if obs.legal_actions[i] {
                    priors[i] = 1.0 / cnt;
                }
            }
        }
        (priors, value)
    }
}

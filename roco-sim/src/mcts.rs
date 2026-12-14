use crate::agents::{Agent, SearchAgent};
use crate::data::SimDatabase;
use crate::effects::MacroCategory;
use crate::engine::{step, SimConfig};
use crate::math::{calculate_hit_damage, compute_stats, type_multiplier, PVP_LEVEL};
use crate::nn::PolicyValueNet;
use crate::state::{Action, BattleState, Side, TurnPhase, NUM_ACTIONS};
use rand::seq::SliceRandom;
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::collections::HashMap;
use std::sync::Arc;

pub trait LeafEvaluator {
    /// Returns `(policy_priors[NUM_ACTIONS], value_in_minus1_to_1)` from `side`'s perspective.
    fn evaluate(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
    ) -> ([f32; NUM_ACTIONS], f32);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct HeuristicLeafEvaluator;

impl LeafEvaluator for HeuristicLeafEvaluator {
    fn evaluate(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
    ) -> ([f32; NUM_ACTIONS], f32) {
        let mut priors = [0.0_f32; NUM_ACTIONS];
        let legal = state.legal_actions(side, db);
        let raw_val = SearchAgent::evaluate_state(state, side, db);
        let value = (raw_val / 220.0).tanh() as f32;

        let my_t = &state.teams[side.idx()];
        let op_t = &state.teams[side.opponent().idx()];
        let my_a = my_t.active_pet();
        let op_a = op_t.active_pet();

        let mut logits = [f32::NEG_INFINITY; NUM_ACTIONS];
        for i in 0..NUM_ACTIONS {
            if !legal[i] {
                continue;
            }
            logits[i] = match Action::from_index(i) {
                Some(Action::UseSkill(slot)) => {
                    let slot = slot as usize;
                    if let Some(&sid) = my_a.skills.get(slot) {
                        let sk = &db.skills[sid];
                        let cost = state.effective_skill_cost(side, slot, db);
                        match sk.macro_cat {
                            MacroCategory::Attack => {
                                let pwr =
                                    sk.power.unwrap_or(60) + my_a.skill_perm_power_bonus[slot];
                                let is_phys = sk.category == "物理";
                                let a_s = if is_phys {
                                    my_a.stats.atk
                                } else {
                                    my_a.stats.matk
                                } as f64;
                                let d_s = if is_phys {
                                    op_a.stats.def
                                } else {
                                    op_a.stats.mdef
                                } as f64;
                                let dmg = calculate_hit_damage(
                                    a_s,
                                    d_s,
                                    pwr,
                                    &my_a.types,
                                    &sk.skill_type,
                                    &op_a.types,
                                    &db.type_chart,
                                    cfg.resist_rule,
                                    1.0,
                                    state.weather,
                                    1.0,
                                    0.0,
                                    sk.base_hits
                                        + if sk.is_combo_skill {
                                            my_a.combo_bonus
                                        } else {
                                            0
                                        },
                                    1.0,
                                    PVP_LEVEL,
                                );
                                let pct = (dmg as f64 / op_a.max_hp.max(1) as f64) * 100.0;
                                ((pct / 25.0) - cost as f64 * 0.12) as f32
                            }
                            MacroCategory::Defense => {
                                if my_a.hp_pct() < 60.0 {
                                    1.2
                                } else {
                                    0.5
                                }
                            }
                            MacroCategory::Status => 0.7 - cost as f32 * 0.08,
                        }
                    } else {
                        0.0
                    }
                }
                Some(Action::Switch(s)) => {
                    let p = &my_t.pets[s as usize];
                    let off_m = p
                        .types
                        .iter()
                        .map(|t| {
                            type_multiplier(&db.type_chart, t, &op_a.types, cfg.resist_rule)
                        })
                        .fold(0.0_f64, f64::max);
                    let def_m = op_a
                        .types
                        .iter()
                        .map(|t| type_multiplier(&db.type_chart, t, &p.types, cfg.resist_rule))
                        .fold(0.0_f64, f64::max);
                    ((off_m - def_m) * 0.6 + (p.hp_pct() / 100.0) * 0.4 - 0.5) as f32
                }
                Some(Action::GatherEnergy) => {
                    if my_a.energy <= 2 {
                        1.6
                    } else {
                        -0.4
                    }
                }
                Some(Action::WishImpact) => {
                    let mult = type_multiplier(
                        &db.type_chart,
                        &my_a.bloodline_type,
                        &op_a.types,
                        cfg.resist_rule,
                    );
                    (0.9 * mult) as f32
                }
                _ => 0.0,
            };
        }

        let max_l = logits
            .iter()
            .copied()
            .filter(|x| x.is_finite())
            .fold(f32::NEG_INFINITY, f32::max);
        if max_l.is_finite() {
            let mut sum = 0.0_f32;
            for i in 0..NUM_ACTIONS {
                if logits[i].is_finite() {
                    let e = (logits[i] - max_l).exp();
                    priors[i] = e;
                    sum += e;
                }
            }
            if sum > 0.0 {
                for p in &mut priors {
                    *p /= sum;
                }
            }
        }
        (priors, value)
    }
}

#[derive(Debug, Clone)]
pub struct SearchAnalysis {
    pub winrate: f64,
    pub actions: Vec<(Action, f64, f64)>,
}

struct MctsNode {
    state: BattleState,
    p1_actions: Vec<Action>,
    p2_actions: Vec<Action>,
    p1_priors: Vec<f32>,
    p2_priors: Vec<f32>,
    p1_visits: Vec<u32>,
    p1_value_sum: Vec<f64>,
    p2_visits: Vec<u32>,
    p2_value_sum: Vec<f64>,
    total_visits: u32,
    children: HashMap<(usize, usize), usize>,
}

impl MctsNode {
    fn new<E: LeafEvaluator>(
        state: BattleState,
        perspective_for_pruning: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        evaluator: &E,
    ) -> Self {
        let (p1_priors_all, _) = evaluator.evaluate(&state, Side::P1, db, cfg);
        let (p2_priors_all, _) = evaluator.evaluate(&state, Side::P2, db, cfg);

        let collect_actions = |side: Side, prune_unrevealed_switches: bool| -> Vec<Action> {
            let mask = state.legal_actions(side, db);
            let mut out = Vec::new();
            let mut added_unrev_sw = false;
            for i in 0..NUM_ACTIONS {
                if !mask[i] {
                    continue;
                }
                if prune_unrevealed_switches && (4..10).contains(&i) {
                    let pet_idx = i - 4;
                    if state.teams[side.idx()].pets[pet_idx].revealed_to_opp {
                        if let Some(a) = Action::from_index(i) {
                            out.push(a);
                        }
                    } else if !added_unrev_sw {
                        added_unrev_sw = true;
                        if let Some(a) = Action::from_index(i) {
                            out.push(a);
                        }
                    }
                } else if let Some(a) = Action::from_index(i) {
                    out.push(a);
                }
            }
            if out.is_empty() {
                out.push(Action::NoOp);
            }
            out
        };

        let p1_actions = collect_actions(Side::P1, perspective_for_pruning == Side::P2);
        let p2_actions = collect_actions(Side::P2, perspective_for_pruning == Side::P1);

        let normalize_subset = |actions: &[Action], all_p: &[f32; NUM_ACTIONS]| -> Vec<f32> {
            let mut sub: Vec<f32> = actions
                .iter()
                .map(|a| all_p[a.to_index()].max(1e-4))
                .collect();
            let s: f32 = sub.iter().sum();
            if s > 0.0 {
                for v in &mut sub {
                    *v /= s;
                }
            } else {
                let u = 1.0 / sub.len().max(1) as f32;
                sub.fill(u);
            }
            sub
        };

        let p1_priors = normalize_subset(&p1_actions, &p1_priors_all);
        let p2_priors = normalize_subset(&p2_actions, &p2_priors_all);

        let n1 = p1_actions.len();
        let n2 = p2_actions.len();
        Self {
            state,
            p1_actions,
            p2_actions,
            p1_priors,
            p2_priors,
            p1_visits: vec![0; n1],
            p1_value_sum: vec![0.0; n1],
            p2_visits: vec![0; n2],
            p2_value_sum: vec![0.0; n2],
            total_visits: 0,
            children: HashMap::new(),
        }
    }

    fn select_p1(&self, c_puct: f64) -> usize {
        let sqrt_n = ((self.total_visits.max(1)) as f64).sqrt();
        let mut best_i = 0;
        let mut best_ucb = f64::NEG_INFINITY;
        for i in 0..self.p1_actions.len() {
            let n = self.p1_visits[i] as f64;
            let q = if n > 0.0 {
                self.p1_value_sum[i] / n
            } else {
                0.0
            };
            let u = c_puct * (self.p1_priors[i] as f64) * sqrt_n / (1.0 + n);
            let val = q + u;
            if val > best_ucb {
                best_ucb = val;
                best_i = i;
            }
        }
        best_i
    }

    fn select_p2(&self, c_puct: f64) -> usize {
        let sqrt_n = ((self.total_visits.max(1)) as f64).sqrt();
        let mut best_j = 0;
        let mut best_ucb = f64::NEG_INFINITY;
        for j in 0..self.p2_actions.len() {
            let n = self.p2_visits[j] as f64;
            let q = if n > 0.0 {
                self.p2_value_sum[j] / n
            } else {
                0.0
            };
            let u = c_puct * (self.p2_priors[j] as f64) * sqrt_n / (1.0 + n);
            let val = q + u;
            if val > best_ucb {
                best_ucb = val;
                best_j = j;
            }
        }
        best_j
    }
}

#[derive(Debug, Clone)]
pub struct ISMctsAgent {
    pub num_determinizations: usize,
    pub sims_per_det: usize,
    pub max_depth: usize,
    pub c_puct: f64,
    pub sample_temp: f64,
}

impl Default for ISMctsAgent {
    fn default() -> Self {
        Self {
            num_determinizations: 4,
            sims_per_det: 32,
            max_depth: 4,
            c_puct: 1.4,
            sample_temp: 0.0,
        }
    }
}

impl ISMctsAgent {
    pub fn new(
        num_determinizations: usize,
        sims_per_det: usize,
        max_depth: usize,
        c_puct: f64,
        sample_temp: f64,
    ) -> Self {
        Self {
            num_determinizations,
            sims_per_det,
            max_depth,
            c_puct,
            sample_temp,
        }
    }

    pub fn sample_belief_state(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        det_idx: usize,
        rng: &mut ChaCha8Rng,
    ) -> BattleState {
        let mut belief = state.clone();
        let opp_idx = side.opponent().idx();
        let opp_team = &mut belief.teams[opp_idx];
        let active_idx = opp_team.active;

        let eligible: Vec<usize> = db
            .pets
            .iter()
            .filter(|p| p.learnset.len() >= 4)
            .map(|p| p.id)
            .collect();

        for (i, p) in opp_team.pets.iter_mut().enumerate() {
            if i == active_idx || p.revealed_to_opp {
                let observed: Vec<usize> = p
                    .skills
                    .iter()
                    .enumerate()
                    .filter_map(|(s, &sid)| {
                        if p.revealed_skills.get(s).copied().unwrap_or(false) {
                            Some(sid)
                        } else {
                            None
                        }
                    })
                    .collect();
                let mut inferred = db.infer_likely_skills(&p.name, &observed);
                // On determinization > 0, vary unrevealed slots slightly from pet's learnset
                if det_idx > 0 && observed.len() < 4 {
                    if let Some(&pid) = db.pet_by_name.get(&p.name) {
                        let ls = &db.pets[pid].learnset;
                        if ls.len() >= 4 {
                            let mut pool: Vec<usize> = ls
                                .iter()
                                .copied()
                                .filter(|sid| !observed.contains(sid))
                                .collect();
                            pool.shuffle(rng);
                            inferred = observed;
                            for sid in pool {
                                if inferred.len() >= 4 {
                                    break;
                                }
                                if !inferred.contains(&sid) {
                                    inferred.push(sid);
                                }
                            }
                        }
                    }
                }
                p.skills = inferred;
            } else if let Some(&sample_pid) = eligible.choose(rng) {
                let sp = &db.pets[sample_pid];
                p.species_id = sp.id;
                p.name = sp.name.clone();
                p.types = sp.types.clone();
                p.bloodline_type = sp.types.first().cloned().unwrap_or_else(|| "普通".into());
                let stats = compute_stats(&sp.base_stats, PVP_LEVEL, "平衡", &[]);
                p.stats = stats;
                if p.alive {
                    let frac = p.hp_pct() / 100.0;
                    p.max_hp = stats.hp;
                    p.hp = ((stats.hp as f64) * frac).round().max(1.0) as i32;
                }
                p.skills = db.infer_likely_skills(&sp.name, &[]);
            }
        }
        belief
    }

    pub fn analyze_with_evaluator<E: LeafEvaluator>(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        evaluator: &E,
        rng: &mut ChaCha8Rng,
    ) -> SearchAnalysis {
        let root_legal = state.legal_actions(side, db);
        let root_actions: Vec<Action> = (0..NUM_ACTIONS)
            .filter(|&i| root_legal[i])
            .filter_map(Action::from_index)
            .collect();

        if root_actions.is_empty() {
            return SearchAnalysis {
                winrate: 0.5,
                actions: vec![(Action::NoOp, 1.0, 0.5)],
            };
        }
        if root_actions.len() == 1 {
            let (_, v) = evaluator.evaluate(state, side, db, cfg);
            let wr = 0.5 * (v as f64 + 1.0);
            return SearchAnalysis {
                winrate: wr,
                actions: vec![(root_actions[0], 1.0, wr)],
            };
        }

        let mut agg_visits = vec![0u64; NUM_ACTIONS];
        let mut agg_val_sum = vec![0.0_f64; NUM_ACTIONS];

        let mut sim_cfg = cfg.clone();
        sim_cfg.deterministic_roll = true;
        let mut sim_rng = ChaCha8Rng::seed_from_u64(rng.gen());

        for det_idx in 0..self.num_determinizations.max(1) {
            let det_state = self.sample_belief_state(state, side, db, det_idx, rng);
            let root = MctsNode::new(det_state, side, db, &sim_cfg, evaluator);
            let mut tree = vec![root];

            for _ in 0..self.sims_per_det.max(1) {
                let mut path: Vec<(usize, usize, usize)> = Vec::with_capacity(self.max_depth);
                let mut cur_idx = 0usize;
                let mut leaf_v_p1: Option<f64> = None;

                for depth in 0..self.max_depth.max(1) {
                    if let TurnPhase::Finished { winner } = tree[cur_idx].state.phase {
                        leaf_v_p1 = Some(match winner {
                            Some(Side::P1) => 1.0,
                            Some(Side::P2) => -1.0,
                            None => 0.0,
                        });
                        break;
                    }

                    let i = tree[cur_idx].select_p1(self.c_puct);
                    let j = tree[cur_idx].select_p2(self.c_puct);
                    path.push((cur_idx, i, j));

                    if let Some(&child_idx) = tree[cur_idx].children.get(&(i, j)) {
                        cur_idx = child_idx;
                        continue;
                    }

                    // Expand new joint transition
                    let a1 = tree[cur_idx].p1_actions[i];
                    let a2 = tree[cur_idx].p2_actions[j];
                    let mut next_state = tree[cur_idx].state.clone();
                    let res = step(&mut next_state, a1, a2, db, &sim_cfg, &mut sim_rng);

                    let v_p1 = if let Some(w) = res.winner {
                        match w {
                            Side::P1 => 1.0,
                            Side::P2 => -1.0,
                        }
                    } else if res.done {
                        0.0
                    } else {
                        let (_, vp1) = evaluator.evaluate(&next_state, Side::P1, db, &sim_cfg);
                        let (_, vp2) = evaluator.evaluate(&next_state, Side::P2, db, &sim_cfg);
                        0.5 * (vp1 as f64 - vp2 as f64)
                    };

                    if !res.done && depth + 1 < self.max_depth {
                        let child = MctsNode::new(next_state, side, db, &sim_cfg, evaluator);
                        let child_idx = tree.len();
                        tree.push(child);
                        tree[cur_idx].children.insert((i, j), child_idx);
                    }
                    leaf_v_p1 = Some(v_p1);
                    break;
                }

                let v_p1 = leaf_v_p1.unwrap_or_else(|| {
                    let st = &tree[cur_idx].state;
                    let (_, vp1) = evaluator.evaluate(st, Side::P1, db, &sim_cfg);
                    let (_, vp2) = evaluator.evaluate(st, Side::P2, db, &sim_cfg);
                    0.5 * (vp1 as f64 - vp2 as f64)
                });

                for (n_idx, i, j) in path {
                    let node = &mut tree[n_idx];
                    node.total_visits += 1;
                    node.p1_visits[i] += 1;
                    node.p1_value_sum[i] += v_p1;
                    node.p2_visits[j] += 1;
                    node.p2_value_sum[j] -= v_p1;
                }
            }

            let root = &tree[0];
            match side {
                Side::P1 => {
                    for (idx, a) in root.p1_actions.iter().enumerate() {
                        let ai = a.to_index();
                        agg_visits[ai] += root.p1_visits[idx] as u64;
                        agg_val_sum[ai] += root.p1_value_sum[idx];
                    }
                }
                Side::P2 => {
                    for (idx, a) in root.p2_actions.iter().enumerate() {
                        let ai = a.to_index();
                        agg_visits[ai] += root.p2_visits[idx] as u64;
                        agg_val_sum[ai] += root.p2_value_sum[idx];
                    }
                }
            }
        }

        let total_v: u64 = agg_visits.iter().sum();
        let mut total_val = 0.0_f64;
        let mut actions: Vec<(Action, f64, f64)> = root_actions
            .into_iter()
            .map(|a| {
                let ai = a.to_index();
                let v = agg_visits[ai];
                let q = if v > 0 {
                    agg_val_sum[ai] / v as f64
                } else {
                    0.0
                };
                total_val += agg_val_sum[ai];
                let prob = if total_v > 0 {
                    v as f64 / total_v as f64
                } else {
                    0.0
                };
                let wr = (0.5 * (q + 1.0)).clamp(0.0, 1.0);
                (a, prob, wr)
            })
            .collect();

        actions.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        });

        let root_q = if total_v > 0 {
            total_val / total_v as f64
        } else {
            0.0
        };
        let winrate = (0.5 * (root_q + 1.0)).clamp(0.0, 1.0);
        SearchAnalysis { winrate, actions }
    }
}

impl Agent for ISMctsAgent {
    fn name(&self) -> &str {
        "ISMctsAgent"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        let eval = HeuristicLeafEvaluator;
        let analysis = self.analyze_with_evaluator(state, side, db, cfg, &eval, rng);
        if analysis.actions.is_empty() {
            return Action::GatherEnergy;
        }
        if self.sample_temp > 1e-4 {
            let inv_t = 1.0 / self.sample_temp;
            let weights: Vec<f64> = analysis
                .actions
                .iter()
                .map(|(_, p, _)| p.max(1e-6).powf(inv_t))
                .collect();
            let sum: f64 = weights.iter().sum();
            if sum > 0.0 {
                let mut r: f64 = rng.gen::<f64>() * sum;
                for (idx, w) in weights.iter().enumerate() {
                    r -= *w;
                    if r <= 0.0 {
                        return analysis.actions[idx].0;
                    }
                }
            }
        }
        analysis.actions[0].0
    }
}

#[derive(Debug, Clone)]
pub struct NeuralMctsAgent {
    pub mcts: ISMctsAgent,
    pub net: Arc<PolicyValueNet>,
}

impl NeuralMctsAgent {
    pub fn new(mcts: ISMctsAgent, net: Arc<PolicyValueNet>) -> Self {
        Self { mcts, net }
    }
}

impl Agent for NeuralMctsAgent {
    fn name(&self) -> &str {
        "NeuralMctsAgent(PPO+IS-MCTS)"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        let analysis = self
            .mcts
            .analyze_with_evaluator(state, side, db, cfg, self.net.as_ref(), rng);
        if analysis.actions.is_empty() {
            return Action::GatherEnergy;
        }
        analysis.actions[0].0
    }
}

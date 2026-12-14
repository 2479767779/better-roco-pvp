use crate::data::SimDatabase;
use crate::effects::{MacroCategory, NegativeMark, PositiveMark};
use crate::engine::{step, SimConfig};
use crate::math::{calculate_hit_damage, type_multiplier, CombatStats, ResistRule, PVP_LEVEL};
use crate::nn::PolicyValueNet;
use crate::state::{Action, BattleState, Side, TurnPhase, NUM_ACTIONS};
use rand::seq::SliceRandom;
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rand::SeedableRng;
use std::sync::Arc;

pub trait Agent {
    fn name(&self) -> &str;
    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action;
}

#[derive(Debug, Default)]
pub struct RandomAgent;

impl Agent for RandomAgent {
    fn name(&self) -> &str {
        "RandomAgent"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        _cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        let mask = state.legal_actions(side, db);
        let legal: Vec<usize> = mask
            .iter()
            .enumerate()
            .filter_map(|(i, &ok)| if ok { Some(i) } else { None })
            .collect();
        let chosen = legal.choose(rng).copied().unwrap_or(10);
        Action::from_index(chosen).unwrap_or(Action::GatherEnergy)
    }
}

#[derive(Debug, Default)]
pub struct HeuristicAgent;

impl Agent for HeuristicAgent {
    fn name(&self) -> &str {
        "HeuristicAgent"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        _rng: &mut ChaCha8Rng,
    ) -> Action {
        let obs = state.observe(side, db);
        let my_team = &state.teams[side.idx()];
        let opp_species = &db.pets[obs.opp_active_species];
        let my_active = my_team.active_pet();
        let opp_active = state.teams[side.opponent().idx()].active_pet();

        if matches!(obs.phase, TurnPhase::ForcedSwitch { .. }) {
            let mut best_idx = None;
            let mut best_sc = f64::NEG_INFINITY;
            for i in 4..10 {
                if !obs.legal_actions[i] {
                    continue;
                }
                let p = &my_team.pets[i - 4];
                let off_m = p
                    .types
                    .iter()
                    .map(|t| type_multiplier(&db.type_chart, t, &opp_species.types, cfg.resist_rule))
                    .fold(0.0_f64, f64::max);
                let def_m = opp_species
                    .types
                    .iter()
                    .map(|t| type_multiplier(&db.type_chart, t, &p.types, cfg.resist_rule))
                    .fold(0.0_f64, f64::max);
                let sc = off_m * 35.0 - def_m * 35.0 + p.hp_pct() * 0.4;
                if sc > best_sc {
                    best_sc = sc;
                    best_idx = Some(i);
                }
            }
            return best_idx
                .and_then(Action::from_index)
                .unwrap_or(Action::NoOp);
        }

        // Check severe type disadvantage for switch
        let my_best_stab = my_active
            .types
            .iter()
            .map(|t| type_multiplier(&db.type_chart, t, &opp_species.types, cfg.resist_rule))
            .fold(0.0_f64, f64::max);
        let opp_best_stab = opp_species
            .types
            .iter()
            .map(|t| type_multiplier(&db.type_chart, t, &my_active.types, cfg.resist_rule))
            .fold(0.0_f64, f64::max);

        let mut best_action = Action::GatherEnergy;
        let mut best_score = f64::NEG_INFINITY;

        // Evaluate skills 0..4
        for slot in 0..4 {
            if !obs.legal_actions[slot] {
                continue;
            }
            let Some(&sid) = my_active.skills.get(slot) else {
                continue;
            };
            let sk = &db.skills[sid];
            let cost = state.effective_skill_cost(side, slot, db);
            let sc = match sk.macro_cat {
                MacroCategory::Attack => {
                    let pwr = sk.power.unwrap_or(60) + my_active.skill_perm_power_bonus[slot];
                    let is_phys = sk.category == "物理";
                    let a_s = if is_phys {
                        my_active.stats.atk
                    } else {
                        my_active.stats.matk
                    } as f64;
                    let d_s = if is_phys {
                        opp_active.stats.def
                    } else {
                        opp_active.stats.mdef
                    } as f64;
                    let est = calculate_hit_damage(
                        a_s,
                        d_s,
                        pwr,
                        &my_active.types,
                        &sk.skill_type,
                        &opp_species.types,
                        &db.type_chart,
                        cfg.resist_rule,
                        1.0,
                        obs.weather,
                        1.0,
                        0.0,
                        sk.base_hits + if sk.is_combo_skill { my_active.combo_bonus } else { 0 },
                        1.0,
                        PVP_LEVEL,
                    );
                    let pct = (est as f64 / opp_active.max_hp.max(1) as f64) * 100.0;
                    let ko_bonus = if pct >= obs.opp_active_hp_pct { 90.0 } else { 0.0 };
                    let cd_bonus = if obs.opp_defense_on_cd { 15.0 } else { 0.0 };
                    pct + ko_bonus + cd_bonus - cost as f64 * 3.0
                }
                MacroCategory::Defense => {
                    if obs.my_active_hp_pct < 55.0 {
                        28.0 - cost as f64 * 2.0
                    } else {
                        10.0 - cost as f64 * 2.0
                    }
                }
                MacroCategory::Status => 16.0 - cost as f64 * 2.0,
            };
            if sc > best_score {
                best_score = sc;
                best_action = Action::UseSkill(slot as u8);
            }
        }

        // WishImpact
        if obs.legal_actions[11] {
            let mult = type_multiplier(
                &db.type_chart,
                &my_active.bloodline_type,
                &opp_species.types,
                cfg.resist_rule,
            );
            let sc = 26.0 * mult;
            if sc > best_score {
                best_score = sc;
                best_action = Action::WishImpact;
            }
        }

        // GatherEnergy when low energy or no strong attack
        if obs.legal_actions[10] {
            let ge_sc = if obs.my_active_energy <= 1 {
                38.0
            } else if obs.my_active_energy <= 3 && best_score < 20.0 {
                26.0
            } else {
                2.0
            };
            if ge_sc > best_score {
                best_score = ge_sc;
                best_action = Action::GatherEnergy;
            }
        }

        // Tactical switch if severely disadvantaged
        if opp_best_stab >= 2.0 && my_best_stab <= 1.0 && best_score < 60.0 {
            for i in 4..10 {
                if !obs.legal_actions[i] {
                    continue;
                }
                let p = &my_team.pets[i - 4];
                if p.hp_pct() < 35.0 {
                    continue;
                }
                let off_m = p
                    .types
                    .iter()
                    .map(|t| type_multiplier(&db.type_chart, t, &opp_species.types, cfg.resist_rule))
                    .fold(0.0_f64, f64::max);
                let def_m = opp_species
                    .types
                    .iter()
                    .map(|t| type_multiplier(&db.type_chart, t, &p.types, cfg.resist_rule))
                    .fold(0.0_f64, f64::max);
                if def_m <= 0.5 && off_m >= 1.5 {
                    let sw_sc = 52.0 + off_m * 12.0 - def_m * 15.0;
                    if sw_sc > best_score {
                        best_score = sw_sc;
                        best_action = Action::Switch((i - 4) as u8);
                    }
                }
            }
        }

        best_action
    }
}

#[derive(Debug, Clone)]
pub struct SearchAgent {
    pub rm_iters: usize,
    pub sample_mixed: bool,
}

impl Default for SearchAgent {
    fn default() -> Self {
        Self {
            rm_iters: 32,
            sample_mixed: false,
        }
    }
}

impl SearchAgent {
    pub fn new(rm_iters: usize, sample_mixed: bool) -> Self {
        Self {
            rm_iters,
            sample_mixed,
        }
    }

    /// Build a strictly imperfect-information belief state for `side`:
    /// - Keeps own team & public field info exact
    /// - Replaces opponent's unrevealed skills with inferred likely skills
    /// - Sanitizes opponent's unrevealed bench pets so hidden team info cannot leak
    pub fn build_belief_state(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
    ) -> BattleState {
        let mut belief = state.clone();
        let opp_idx = side.opponent().idx();
        let opp_team = &mut belief.teams[opp_idx];

        let active_idx = opp_team.active;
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
                let inferred = db.infer_likely_skills(&p.name, &observed);
                p.skills = inferred;
            } else {
                // Sanitize unrevealed bench pet identity
                p.name = "未知替补".to_string();
                p.types = vec!["普通".to_string()];
                p.bloodline_type = "普通".to_string();
                p.stats = CombatStats {
                    hp: 400,
                    atk: 200,
                    matk: 200,
                    def: 185,
                    mdef: 185,
                    spd: 200,
                };
                if p.alive {
                    p.max_hp = 400;
                    p.hp = 400;
                }
                p.skills = ["防御", "音波弹", "快速移动", "当头棒喝"]
                    .iter()
                    .filter_map(|n| db.skill_id(n))
                    .collect();
            }
        }
        belief
    }

    pub fn evaluate_state(state: &BattleState, perspective: Side, db: &SimDatabase) -> f64 {
        if let TurnPhase::Finished { winner } = state.phase {
            return match winner {
                Some(w) if w == perspective => 1000.0,
                Some(_) => -1000.0,
                None => 0.0,
            };
        }

        let opp = perspective.opponent();
        let my_t = &state.teams[perspective.idx()];
        let op_t = &state.teams[opp.idx()];

        let my_alive = my_t.alive_count() as f64;
        let op_alive = op_t.alive_count() as f64;

        let my_hp_sum: f64 = my_t.pets.iter().filter(|p| p.alive).map(|p| p.hp_pct()).sum();
        let op_hp_sum: f64 = op_t.pets.iter().filter(|p| p.alive).map(|p| p.hp_pct()).sum();

        let my_en_sum: i32 = my_t.pets.iter().filter(|p| p.alive).map(|p| p.energy).sum();
        let op_en_sum: i32 = op_t.pets.iter().filter(|p| p.alive).map(|p| p.energy).sum();

        let my_a = my_t.active_pet();
        let op_a = op_t.active_pet();

        let mut score = (my_alive - op_alive) * 150.0
            + (my_hp_sum - op_hp_sum) * 1.0
            + (my_en_sum - op_en_sum) as f64 * 1.5;

        // Matchup & immediate tempo on active pair (without fabricating free HP/energy for switching)
        if my_a.alive && op_a.alive {
            let my_off = my_a
                .types
                .iter()
                .map(|t| {
                    type_multiplier(
                        &db.type_chart,
                        t,
                        &op_a.types,
                        ResistRule::Multiplicative,
                    )
                })
                .fold(0.0_f64, f64::max);
            let op_off = op_a
                .types
                .iter()
                .map(|t| {
                    type_multiplier(
                        &db.type_chart,
                        t,
                        &my_a.types,
                        ResistRule::Multiplicative,
                    )
                })
                .fold(0.0_f64, f64::max);
            score += (my_off - op_off) * 7.0;

            if my_a.hp_pct() < 15.0 {
                score -= 6.0;
            }
            if op_a.hp_pct() < 15.0 {
                score += 6.0;
            }

            if state.effective_speed(perspective) > state.effective_speed(opp) {
                score += 4.5;
            }
            if op_a.defense_on_cd && !my_a.defense_on_cd {
                score += 10.0;
            } else if my_a.defense_on_cd && !op_a.defense_on_cd {
                score -= 8.0;
            }
        }

        // Stages & Debuffs
        score += (my_a.stages.atk_up + my_a.stages.matk_up + my_a.stages.def_up) * 18.0;
        score -= (op_a.stages.atk_up + op_a.stages.matk_up + op_a.stages.def_up) * 18.0;
        score -= (my_a.debuffs.freeze + my_a.debuffs.poison + my_a.debuffs.burn) as f64 * 5.0;
        score += (op_a.debuffs.freeze + op_a.debuffs.poison + op_a.debuffs.burn) as f64 * 5.0;
        if my_a.debuffs.leech {
            score -= 10.0;
        }
        if op_a.debuffs.leech {
            score += 10.0;
        }

        // Field Marks
        score += my_t.marks.pos_stacks(PositiveMark::Photosynthesis) as f64 * 12.0;
        score -= op_t.marks.pos_stacks(PositiveMark::Photosynthesis) as f64 * 12.0;
        score += op_t.marks.neg_stacks(NegativeMark::Thorns) as f64 * 10.0;
        score -= my_t.marks.neg_stacks(NegativeMark::Thorns) as f64 * 10.0;
        score += crate::math::starfall_execute_damage(
            op_t.marks.neg_stacks(NegativeMark::Starfall),
        ) as f64
            * 0.25;
        score -= crate::math::starfall_execute_damage(
            my_t.marks.neg_stacks(NegativeMark::Starfall),
        ) as f64
            * 0.25;

        score
    }

    fn resolve_forced_if_needed(
        sim: &mut BattleState,
        perspective: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) {
        if let TurnPhase::ForcedSwitch { p1_needs, p2_needs } = sim.phase {
            let pick_best = |side: Side, needs: bool| -> Action {
                if !needs {
                    return Action::NoOp;
                }
                let mask = sim.legal_actions(side, db);
                let mut best = Action::NoOp;
                let mut best_val = f64::NEG_INFINITY;
                let opp_a = sim.teams[side.opponent().idx()].active_pet();
                for i in 4..10 {
                    if !mask[i] {
                        continue;
                    }
                    let p = &sim.teams[side.idx()].pets[i - 4];
                    let off_m = p
                        .types
                        .iter()
                        .map(|t| type_multiplier(&db.type_chart, t, &opp_a.types, cfg.resist_rule))
                        .fold(0.0_f64, f64::max);
                    let def_m = opp_a
                        .types
                        .iter()
                        .map(|t| type_multiplier(&db.type_chart, t, &p.types, cfg.resist_rule))
                        .fold(0.0_f64, f64::max);
                    let sc = (off_m - def_m) * 20.0 + p.hp_pct() * 0.4;
                    if sc > best_val {
                        best_val = sc;
                        best = Action::Switch((i - 4) as u8);
                    }
                }
                best
            };
            let a1 = pick_best(Side::P1, p1_needs);
            let a2 = pick_best(Side::P2, p2_needs);
            let _ = step(sim, a1, a2, db, cfg, rng);
            let _ = perspective;
        }
    }

    /// Computes Nash mixed strategy probabilities and EVs across all legal actions.
    pub fn solve_action_distribution(
        &self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
    ) -> Vec<(Action, f64, f64)> {
        let belief = self.build_belief_state(state, side, db);
        let my_mask = belief.legal_actions(side, db);
        let my_actions: Vec<Action> = (0..NUM_ACTIONS)
            .filter(|&i| my_mask[i])
            .filter_map(Action::from_index)
            .collect();

        if my_actions.is_empty() {
            return vec![(Action::NoOp, 1.0, 0.0)];
        }

        let mut det_cfg = cfg.clone();
        det_cfg.deterministic_roll = true;
        let mut sim_rng = ChaCha8Rng::seed_from_u64(0);

        if matches!(belief.phase, TurnPhase::ForcedSwitch { .. }) {
            let mut scored: Vec<(Action, f64, f64)> = my_actions
                .into_iter()
                .map(|act| {
                    let mut sim = belief.clone();
                    let (a1, a2) = match side {
                        Side::P1 => (act, Action::NoOp),
                        Side::P2 => (Action::NoOp, act),
                    };
                    let _ = step(&mut sim, a1, a2, db, &det_cfg, &mut sim_rng);
                    let v = Self::evaluate_state(&sim, side, db);
                    (act, 0.0, v)
                })
                .collect();
            scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
            if let Some(first) = scored.first_mut() {
                first.1 = 1.0;
            }
            return scored;
        }

        // Build compact opponent legal action list (skills + GatherEnergy + WishImpact + revealed switches + <=1 unrevealed switch)
        let opp = side.opponent();
        let opp_mask = belief.legal_actions(opp, db);
        let mut opp_actions = Vec::new();
        let mut added_unrevealed_sw = false;
        for i in 0..NUM_ACTIONS {
            if !opp_mask[i] {
                continue;
            }
            if (4..10).contains(&i) {
                let pet_idx = i - 4;
                if belief.teams[opp.idx()].pets[pet_idx].revealed_to_opp {
                    if let Some(a) = Action::from_index(i) {
                        opp_actions.push(a);
                    }
                } else if !added_unrevealed_sw {
                    added_unrevealed_sw = true;
                    if let Some(a) = Action::from_index(i) {
                        opp_actions.push(a);
                    }
                }
            } else if let Some(a) = Action::from_index(i) {
                opp_actions.push(a);
            }
        }
        if opp_actions.is_empty() {
            opp_actions.push(Action::GatherEnergy);
        }

        let m = my_actions.len();
        let n = opp_actions.len();
        let mut payoff = vec![vec![0.0_f64; n]; m];
        for (i, &a_my) in my_actions.iter().enumerate() {
            for (j, &a_op) in opp_actions.iter().enumerate() {
                let mut sim = belief.clone();
                let (a1, a2) = match side {
                    Side::P1 => (a_my, a_op),
                    Side::P2 => (a_op, a_my),
                };
                let _ = step(&mut sim, a1, a2, db, &det_cfg, &mut sim_rng);
                Self::resolve_forced_if_needed(&mut sim, side, db, &det_cfg, &mut sim_rng);
                payoff[i][j] = Self::evaluate_state(&sim, side, db);
            }
        }

        // Regret Matching+ (RM+)
        let mut r_my = vec![0.0_f64; m];
        let mut r_op = vec![0.0_f64; n];
        let mut p_sum = vec![0.0_f64; m];
        let mut q_sum = vec![0.0_f64; n];

        let mut p = vec![1.0 / m as f64; m];
        let mut q = vec![1.0 / n as f64; n];

        for _ in 0..self.rm_iters.max(1) {
            let mut my_row_val = vec![0.0_f64; m];
            let mut op_col_val = vec![0.0_f64; n];
            let mut game_val = 0.0_f64;

            for i in 0..m {
                for j in 0..n {
                    let v = payoff[i][j];
                    my_row_val[i] += q[j] * v;
                    op_col_val[j] += p[i] * v;
                    game_val += p[i] * q[j] * v;
                }
            }

            for i in 0..m {
                r_my[i] = (r_my[i] + (my_row_val[i] - game_val)).max(0.0);
                p_sum[i] += p[i];
            }
            for j in 0..n {
                // Minimizer regret
                r_op[j] = (r_op[j] + (game_val - op_col_val[j])).max(0.0);
                q_sum[j] += q[j];
            }

            let sum_rm: f64 = r_my.iter().sum();
            if sum_rm > 1e-9 {
                for i in 0..m {
                    p[i] = r_my[i] / sum_rm;
                }
            } else {
                for i in 0..m {
                    p[i] = 1.0 / m as f64;
                }
            }

            let sum_ro: f64 = r_op.iter().sum();
            if sum_ro > 1e-9 {
                for j in 0..n {
                    q[j] = r_op[j] / sum_ro;
                }
            } else {
                for j in 0..n {
                    q[j] = 1.0 / n as f64;
                }
            }
        }

        let avg_p_tot: f64 = p_sum.iter().sum();
        let avg_q_tot: f64 = q_sum.iter().sum();
        let avg_p: Vec<f64> = if avg_p_tot > 0.0 {
            p_sum.iter().map(|v| v / avg_p_tot).collect()
        } else {
            vec![1.0 / m as f64; m]
        };
        let avg_q: Vec<f64> = if avg_q_tot > 0.0 {
            q_sum.iter().map(|v| v / avg_q_tot).collect()
        } else {
            vec![1.0 / n as f64; n]
        };

        let mut out: Vec<(Action, f64, f64)> = (0..m)
            .map(|i| {
                let ev: f64 = (0..n).map(|j| avg_q[j] * payoff[i][j]).sum();
                (my_actions[i], avg_p[i], ev)
            })
            .collect();
        out.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
        });
        out
    }
}

impl Agent for SearchAgent {
    fn name(&self) -> &str {
        "SearchAgent(Nash-RM+)"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        let dist = self.solve_action_distribution(state, side, db, cfg);
        if dist.is_empty() {
            return Action::GatherEnergy;
        }
        if self.sample_mixed {
            let r: f64 = rng.gen();
            let mut acc = 0.0;
            for &(act, prob, _) in &dist {
                acc += prob;
                if r <= acc {
                    return act;
                }
            }
        }
        dist[0].0
    }
}

#[derive(Debug, Clone)]
pub struct NeuralAgent {
    pub net: Arc<PolicyValueNet>,
    pub sample_temp: f64,
}

impl NeuralAgent {
    pub fn new(net: Arc<PolicyValueNet>, sample_temp: f64) -> Self {
        Self { net, sample_temp }
    }
}

impl Agent for NeuralAgent {
    fn name(&self) -> &str {
        "NeuralAgent(PPO)"
    }

    fn select_action(
        &mut self,
        state: &BattleState,
        side: Side,
        db: &SimDatabase,
        _cfg: &SimConfig,
        rng: &mut ChaCha8Rng,
    ) -> Action {
        let obs = state.observe(side, db);
        let feat = obs.to_feature_vec();
        let (logits, _) = self.net.forward(&feat);

        if self.sample_temp > 1e-4 {
            let inv_t = 1.0 / self.sample_temp as f32;
            let mut max_l = f32::NEG_INFINITY;
            for i in 0..NUM_ACTIONS {
                if obs.legal_actions[i] {
                    max_l = max_l.max(logits[i] * inv_t);
                }
            }
            let mut probs = [0.0_f64; NUM_ACTIONS];
            let mut sum = 0.0_f64;
            for i in 0..NUM_ACTIONS {
                if obs.legal_actions[i] {
                    let e = ((logits[i] * inv_t) - max_l).clamp(-40.0, 40.0).exp() as f64;
                    probs[i] = e;
                    sum += e;
                }
            }
            if sum > 0.0 {
                let mut r = rng.gen::<f64>() * sum;
                for i in 0..NUM_ACTIONS {
                    if obs.legal_actions[i] {
                        r -= probs[i];
                        if r <= 0.0 {
                            return Action::from_index(i).unwrap_or(Action::GatherEnergy);
                        }
                    }
                }
            }
        }

        let mut best_idx = None;
        let mut best_logit = f32::NEG_INFINITY;
        for i in 0..NUM_ACTIONS {
            if obs.legal_actions[i] && logits[i] > best_logit {
                best_logit = logits[i];
                best_idx = Some(i);
            }
        }
        best_idx
            .and_then(Action::from_index)
            .unwrap_or(Action::GatherEnergy)
    }
}

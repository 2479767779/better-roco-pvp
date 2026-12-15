use crate::agents::{Agent, HeuristicAgent, RandomAgent, SearchAgent};
use crate::data::{CustomMatchupConfig, SimDatabase};
use crate::engine::{step, SimConfig};
use crate::state::{Action, BattleState, Side, TurnPhase, NUM_ACTIONS, OBS_DIM};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::Path;
use std::slice;

pub struct VecEnvHandle {
    db: SimDatabase,
    cfg: SimConfig,
    envs: Vec<BattleState>,
    rngs: Vec<ChaCha8Rng>,
    team_mode: u32,
    opp_mode: u32,
    episode_counter: u64,
    custom_matchup: Option<CustomMatchupConfig>,
}

fn spawn_match(
    db: &SimDatabase,
    team_mode: u32,
    custom_matchup: Option<&CustomMatchupConfig>,
    ep_idx: u64,
    rng: &mut ChaCha8Rng,
) -> BattleState {
    let effective_mode = match team_mode {
        3 => {
            let m = ep_idx % 10;
            if m < 7 {
                2
            } else if m < 9 {
                1
            } else {
                0
            }
        }
        5 => {
            if ep_idx % 4 == 0 && custom_matchup.is_some() {
                4
            } else {
                2
            }
        }
        other => other,
    };

    if effective_mode == 4 {
        if let Some(cfg) = custom_matchup {
            let (t1, t2, m1, m2) = db.resolve_matchup(cfg, rng);
            return BattleState::new_with_magic(db, &t1, &t2, &m1, &m2)
                .expect("Failed to create custom BattleState in FFI");
        }
    }

    match effective_mode {
        0 => {
            let t1 = db.default_meta_team_a();
            let t2 = db.default_meta_team_a();
            BattleState::new(db, &t1, &t2).expect("Failed to create BattleState in FFI")
        }
        1 => {
            let (t1, t2) = if ep_idx % 2 == 0 {
                (db.default_meta_team_a(), db.default_meta_team_b())
            } else {
                (db.default_meta_team_b(), db.default_meta_team_a())
            };
            BattleState::new(db, &t1, &t2).expect("Failed to create BattleState in FFI")
        }
        _ => {
            let (t1, m1) = db.random_team_and_magic(rng, 6);
            let (t2, m2) = db.random_team_and_magic(rng, 6);
            BattleState::new_with_magic(db, &t1, &t2, &m1, &m2)
                .expect("Failed to create random BattleState in FFI")
        }
    }
}

fn write_obs_and_mask(
    state: &BattleState,
    side: Side,
    db: &SimDatabase,
    obs_slice: &mut [f32],
    mask_slice: &mut [u8],
) {
    let obs = state.observe(side, db);
    let feat = obs.to_feature_vec();
    obs_slice.copy_from_slice(&feat);
    for (k, &ok) in obs.legal_actions.iter().enumerate() {
        mask_slice[k] = if ok { 1 } else { 0 };
    }
}

#[inline]
fn potential(state: &BattleState) -> f32 {
    let alive_diff =
        state.teams[0].alive_count() as f32 - state.teams[1].alive_count() as f32;
    let hp1: f64 = state.teams[0]
        .pets
        .iter()
        .filter(|p| p.alive)
        .map(|p| p.hp_pct())
        .sum();
    let hp2: f64 = state.teams[1]
        .pets
        .iter()
        .filter(|p| p.alive)
        .map(|p| p.hp_pct())
        .sum();
    alive_diff * 0.12 + ((hp1 - hp2) as f32) * 0.0015
}

#[no_mangle]
pub extern "C" fn roco_obs_dim() -> usize {
    OBS_DIM
}

#[no_mangle]
pub extern "C" fn roco_num_actions() -> usize {
    NUM_ACTIONS
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_new(
    data_dir: *const c_char,
    num_envs: usize,
    team_mode: u32,
    opp_mode: u32,
    seed: u64,
) -> *mut VecEnvHandle {
    let db_res = if data_dir.is_null() {
        SimDatabase::load_default()
    } else {
        match CStr::from_ptr(data_dir).to_str() {
            Ok(s) if !s.trim().is_empty() => SimDatabase::load_from_dir(Path::new(s)),
            _ => SimDatabase::load_default(),
        }
    };
    let Ok(db) = db_res else {
        return std::ptr::null_mut();
    };

    let n = num_envs.max(1);
    let mut rngs = Vec::with_capacity(n);
    let mut envs = Vec::with_capacity(n);
    let mut ep = 0u64;
    for i in 0..n {
        let mut r = ChaCha8Rng::seed_from_u64(seed.wrapping_add((i as u64 + 1) * 10007));
        envs.push(spawn_match(&db, team_mode, None, ep, &mut r));
        rngs.push(r);
        ep += 1;
    }

    let handle = Box::new(VecEnvHandle {
        db,
        cfg: SimConfig::default(),
        envs,
        rngs,
        team_mode,
        opp_mode,
        episode_counter: ep,
        custom_matchup: None,
    });
    Box::into_raw(handle)
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_free(handle: *mut VecEnvHandle) {
    if !handle.is_null() {
        drop(Box::from_raw(handle));
    }
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_set_opp_mode(handle: *mut VecEnvHandle, opp_mode: u32) {
    if let Some(h) = handle.as_mut() {
        h.opp_mode = opp_mode;
    }
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_set_team_mode(handle: *mut VecEnvHandle, team_mode: u32) {
    if let Some(h) = handle.as_mut() {
        h.team_mode = team_mode;
    }
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_set_custom_matchup_json(
    handle: *mut VecEnvHandle,
    json_str: *const c_char,
) -> i32 {
    let Some(h) = handle.as_mut() else {
        return 0;
    };
    if json_str.is_null() {
        h.custom_matchup = None;
        return 1;
    }
    let Ok(s) = CStr::from_ptr(json_str).to_str() else {
        return 0;
    };
    if s.trim().is_empty() {
        h.custom_matchup = None;
        return 1;
    }
    match serde_json::from_str::<CustomMatchupConfig>(s) {
        Ok(cfg) => {
            h.custom_matchup = Some(cfg);
            1
        }
        Err(_) => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_reset(
    handle: *mut VecEnvHandle,
    obs_p1: *mut f32,
    mask_p1: *mut u8,
    obs_p2: *mut f32,
    mask_p2: *mut u8,
) {
    let Some(h) = handle.as_mut() else {
        return;
    };
    let n = h.envs.len();
    let obs1 = slice::from_raw_parts_mut(obs_p1, n * OBS_DIM);
    let m1 = slice::from_raw_parts_mut(mask_p1, n * NUM_ACTIONS);

    for i in 0..n {
        h.episode_counter += 1;
        h.envs[i] = spawn_match(
            &h.db,
            h.team_mode,
            h.custom_matchup.as_ref(),
            h.episode_counter,
            &mut h.rngs[i],
        );
        write_obs_and_mask(
            &h.envs[i],
            Side::P1,
            &h.db,
            &mut obs1[i * OBS_DIM..(i + 1) * OBS_DIM],
            &mut m1[i * NUM_ACTIONS..(i + 1) * NUM_ACTIONS],
        );
        if !obs_p2.is_null() && !mask_p2.is_null() {
            let obs2 = slice::from_raw_parts_mut(obs_p2, n * OBS_DIM);
            let m2 = slice::from_raw_parts_mut(mask_p2, n * NUM_ACTIONS);
            write_obs_and_mask(
                &h.envs[i],
                Side::P2,
                &h.db,
                &mut obs2[i * OBS_DIM..(i + 1) * OBS_DIM],
                &mut m2[i * NUM_ACTIONS..(i + 1) * NUM_ACTIONS],
            );
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn roco_vec_step(
    handle: *mut VecEnvHandle,
    act_p1: *const u8,
    act_p2: *const u8,
    obs_p1: *mut f32,
    mask_p1: *mut u8,
    obs_p2: *mut f32,
    mask_p2: *mut u8,
    rew_p1: *mut f32,
    dones: *mut u8,
    winners: *mut i8,
) {
    let Some(h) = handle.as_mut() else {
        return;
    };
    let n = h.envs.len();
    let a1_slice = slice::from_raw_parts(act_p1, n);
    let obs1 = slice::from_raw_parts_mut(obs_p1, n * OBS_DIM);
    let m1 = slice::from_raw_parts_mut(mask_p1, n * NUM_ACTIONS);
    let rew_slice = slice::from_raw_parts_mut(rew_p1, n);
    let done_slice = slice::from_raw_parts_mut(dones, n);
    let win_slice = slice::from_raw_parts_mut(winners, n);

    let mut rand_agent = RandomAgent;
    let mut heur_agent = HeuristicAgent;
    let mut search_agent = SearchAgent::default();

    for i in 0..n {
        let env = &mut h.envs[i];
        let rng = &mut h.rngs[i];
        let phi_before = potential(env);

        let a1 = Action::from_index(a1_slice[i] as usize).unwrap_or(Action::GatherEnergy);
        let a2 = match h.opp_mode {
            0 => {
                if !act_p2.is_null() {
                    let a2_slice = slice::from_raw_parts(act_p2, n);
                    Action::from_index(a2_slice[i] as usize).unwrap_or(Action::GatherEnergy)
                } else {
                    rand_agent.select_action(env, Side::P2, &h.db, &h.cfg, rng)
                }
            }
            1 => rand_agent.select_action(env, Side::P2, &h.db, &h.cfg, rng),
            2 => heur_agent.select_action(env, Side::P2, &h.db, &h.cfg, rng),
            _ => search_agent.select_action(env, Side::P2, &h.db, &h.cfg, rng),
        };

        let res = step(env, a1, a2, &h.db, &h.cfg, rng);
        let phi_after = potential(env);
        let mut r = (phi_after - phi_before).clamp(-0.35, 0.35);

        if res.done {
            done_slice[i] = 1;
            let w_code = match env.phase {
                TurnPhase::Finished {
                    winner: Some(Side::P1),
                } => {
                    r += 1.0;
                    1i8
                }
                TurnPhase::Finished {
                    winner: Some(Side::P2),
                } => {
                    r -= 1.0;
                    -1i8
                }
                _ => 0i8,
            };
            win_slice[i] = w_code;
            h.episode_counter += 1;
            *env = spawn_match(
                &h.db,
                h.team_mode,
                h.custom_matchup.as_ref(),
                h.episode_counter,
                rng,
            );
        } else {
            done_slice[i] = 0;
            win_slice[i] = 0;
        }
        rew_slice[i] = r;

        write_obs_and_mask(
            env,
            Side::P1,
            &h.db,
            &mut obs1[i * OBS_DIM..(i + 1) * OBS_DIM],
            &mut m1[i * NUM_ACTIONS..(i + 1) * NUM_ACTIONS],
        );
        if !obs_p2.is_null() && !mask_p2.is_null() {
            let obs2 = slice::from_raw_parts_mut(obs_p2, n * OBS_DIM);
            let m2 = slice::from_raw_parts_mut(mask_p2, n * NUM_ACTIONS);
            write_obs_and_mask(
                env,
                Side::P2,
                &h.db,
                &mut obs2[i * OBS_DIM..(i + 1) * OBS_DIM],
                &mut m2[i * NUM_ACTIONS..(i + 1) * NUM_ACTIONS],
            );
        }
    }
}

"""Curriculum + Fictitious Self-Play PPO trainer for Better Roco PVP."""

from __future__ import annotations

import argparse
import datetime as dt
import json
import time
from pathlib import Path
import numpy as np

from env import VecRocoEnv
from onnx_export import export_mlp_onnx, save_json_checkpoint

ROOT = Path(__file__).resolve().parents[1]


def init_weights(obs_dim: int, h1: int, h2: int, num_actions: int, rng: np.random.Generator) -> dict[str, np.ndarray]:
    def ortho_or_he(rows: int, cols: int, scale: float) -> np.ndarray:
        return (rng.standard_normal((rows, cols)).astype(np.float32) * scale)

    return {
        "w1": ortho_or_he(h1, obs_dim, np.sqrt(2.0 / obs_dim)),
        "b1": np.zeros(h1, dtype=np.float32),
        "w2": ortho_or_he(h2, h1, np.sqrt(2.0 / h1)),
        "b2": np.zeros(h2, dtype=np.float32),
        "wp": ortho_or_he(num_actions, h2, 0.01),
        "bp": np.zeros(num_actions, dtype=np.float32),
        "wv": ortho_or_he(1, h2, 0.1),
        "bv": np.zeros(1, dtype=np.float32),
    }


def forward(
    w: dict[str, np.ndarray],
    obs: np.ndarray,
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    z1 = obs @ w["w1"].T + w["b1"]
    h1 = np.maximum(0.0, z1)
    z2 = h1 @ w["w2"].T + w["b2"]
    h2 = np.maximum(0.0, z2)
    logits = h2 @ w["wp"].T + w["bp"]
    v_raw = h2 @ w["wv"].T + w["bv"]
    value = np.tanh(v_raw)[:, 0]
    cache = {"obs": obs, "z1": z1, "h1": h1, "z2": z2, "h2": h2, "value": value}
    return logits, value, cache


def masked_softmax_logprobs(logits: np.ndarray, mask: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    valid = mask > 0
    neg_inf = np.full_like(logits, -1e9, dtype=np.float32)
    masked = np.where(valid, logits, neg_inf)
    max_l = np.max(masked, axis=-1, keepdims=True)
    shifted = masked - max_l
    exp_l = np.where(valid, np.exp(np.clip(shifted, -40.0, 40.0)), 0.0)
    sum_exp = np.maximum(np.sum(exp_l, axis=-1, keepdims=True), 1e-12)
    probs = exp_l / sum_exp
    log_probs = shifted - np.log(sum_exp)
    return probs, log_probs


def sample_actions(probs: np.ndarray, mask: np.ndarray, rng: np.random.Generator) -> np.ndarray:
    n = probs.shape[0]
    acts = np.zeros(n, dtype=np.uint8)
    for i in range(n):
        p = probs[i].astype(np.float64)
        p[mask[i] == 0] = 0.0
        s = p.sum()
        if s <= 0.0:
            legal = np.flatnonzero(mask[i])
            acts[i] = int(rng.choice(legal)) if len(legal) else 10
        else:
            p /= s
            acts[i] = int(rng.choice(len(p), p=p))
    return acts


def greedy_actions(logits: np.ndarray, mask: np.ndarray) -> np.ndarray:
    neg_inf = np.full_like(logits, -1e9, dtype=np.float32)
    masked = np.where(mask > 0, logits, neg_inf)
    return np.argmax(masked, axis=-1).astype(np.uint8)


class AdamOptimizer:
    def __init__(self, weights: dict[str, np.ndarray], lr: float = 3e-4) -> None:
        self.lr = lr
        self.t = 0
        self.m = {k: np.zeros_like(v) for k, v in weights.items()}
        self.v = {k: np.zeros_like(v) for k, v in weights.items()}

    def step(self, weights: dict[str, np.ndarray], grads: dict[str, np.ndarray], max_norm: float = 0.5) -> None:
        total_sq = sum(float(np.sum(g * g)) for g in grads.values())
        norm = np.sqrt(total_sq)
        scale = min(1.0, max_norm / max(norm, 1e-8))
        self.t += 1
        b1, b2, eps = 0.9, 0.999, 1e-8
        bc1 = 1.0 - b1 ** self.t
        bc2 = 1.0 - b2 ** self.t
        for k in weights:
            g = grads[k] * scale
            self.m[k] = b1 * self.m[k] + (1.0 - b1) * g
            self.v[k] = b2 * self.v[k] + (1.0 - b2) * (g * g)
            m_hat = self.m[k] / bc1
            v_hat = self.v[k] / bc2
            weights[k] -= self.lr * m_hat / (np.sqrt(v_hat) + eps)


def evaluate_vs(
    weights: dict[str, np.ndarray],
    opp_mode: int,
    team_mode: int = VecRocoEnv.TEAM_MIXED,
    num_envs: int = 16,
    max_steps: int = 180,
    seed: int = 999,
) -> tuple[float, int]:
    wins = 0
    losses = 0
    with VecRocoEnv(num_envs=num_envs, team_mode=team_mode, opp_mode=opp_mode, seed=seed) as ev:
        obs1, mask1, _, _ = ev.reset()
        for _ in range(max_steps):
            logits, _, _ = forward(weights, obs1)
            acts = greedy_actions(logits, mask1)
            obs1, mask1, _, _, _, dones, winners = ev.step(acts)
            for i in range(num_envs):
                if dones[i]:
                    if winners[i] == 1:
                        wins += 1
                    elif winners[i] == -1:
                        losses += 1
    total = wins + losses
    return (wins / max(total, 1)), total


def count_params(w: dict[str, np.ndarray]) -> int:
    return int(sum(v.size for v in w.values()))


def write_telemetry(
    history_path: Path,
    public_path: Path,
    meta: dict,
    history: list[dict],
) -> None:
    history_path.parent.mkdir(parents=True, exist_ok=True)
    history_path.write_text(
        json.dumps({"meta": meta, "history": history}, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )

    existing: dict = {}
    if public_path.exists():
        try:
            existing = json.loads(public_path.read_text(encoding="utf-8"))
        except Exception:
            existing = {}
    existing["meta"] = meta
    existing["history"] = history
    public_path.parent.mkdir(parents=True, exist_ok=True)
    public_path.write_text(
        json.dumps(existing, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )


def train(args: argparse.Namespace) -> None:
    rng = np.random.default_rng(args.seed)
    env = VecRocoEnv(
        num_envs=args.envs,
        team_mode=VecRocoEnv.TEAM_MIXED,
        opp_mode=VecRocoEnv.OPP_RANDOM,
        seed=args.seed,
    )
    weights = init_weights(env.obs_dim, args.hidden, args.hidden, env.num_actions, rng)
    opt = AdamOptimizer(weights, lr=args.lr)

    snapshot_pool: list[dict[str, np.ndarray]] = [{k: v.copy() for k, v in weights.items()}]
    best_weights = {k: v.copy() for k, v in weights.items()}
    best_score = -1.0
    best_vs_rand = 0.0
    best_vs_heur = 0.0
    history: list[dict] = []
    param_count = count_params(weights)

    history_path = Path(args.history_out)
    public_path = Path(args.public_out)
    json_path = ROOT / "data" / "models" / "pvp_policy_value.json"
    onnx_path = ROOT / "data" / "models" / "pvp_policy_value.onnx"

    obs1, mask1, obs2, mask2 = env.reset()
    n_envs = args.envs
    steps_per_rollout = args.rollout_steps
    gamma = 0.99
    lam = 0.95
    clip_eps = 0.2
    vf_coef = 0.5
    ent_coef = 0.015

    t_start = time.perf_counter()
    total_env_steps = 0

    def build_meta(status: str, upd_done: int, elapsed: float) -> dict:
        return {
            "status": status,
            "updated_at": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
            "updates_completed": upd_done,
            "total_updates": args.updates,
            "envs": args.envs,
            "rollout_steps": args.rollout_steps,
            "lr": args.lr,
            "obs_dim": env.obs_dim,
            "hidden": args.hidden,
            "num_actions": env.num_actions,
            "param_count": param_count,
            "best_score": round(float(best_score), 4),
            "best_vs_random": round(float(best_vs_rand), 4),
            "best_vs_heuristic": round(float(best_vs_heur), 4),
            "total_env_steps": int(total_env_steps),
            "elapsed_sec": round(float(elapsed), 2),
            "steps_per_sec": round(float(total_env_steps / max(elapsed, 1e-6)), 1),
            "onnx_bytes": onnx_path.stat().st_size if onnx_path.exists() else 0,
            "json_bytes": json_path.stat().st_size if json_path.exists() else 0,
        }

    write_telemetry(history_path, public_path, build_meta("running", 0, 0.0), history)

    for upd in range(1, args.updates + 1):
        frac = upd / args.updates
        if frac <= 0.25:
            stage_name = "Random"
            env.set_opp_mode(VecRocoEnv.OPP_RANDOM)
        elif frac <= 0.60:
            stage_name = "Heuristic"
            env.set_opp_mode(VecRocoEnv.OPP_HEURISTIC)
        else:
            stage_name = "SelfPlay"
            env.set_opp_mode(VecRocoEnv.OPP_SELFPLAY)

        opp_snap = snapshot_pool[int(rng.integers(0, len(snapshot_pool)))]

        buf_obs = np.zeros((steps_per_rollout, n_envs, env.obs_dim), dtype=np.float32)
        buf_mask = np.zeros((steps_per_rollout, n_envs, env.num_actions), dtype=np.uint8)
        buf_act = np.zeros((steps_per_rollout, n_envs), dtype=np.int64)
        buf_logp = np.zeros((steps_per_rollout, n_envs), dtype=np.float32)
        buf_val = np.zeros((steps_per_rollout, n_envs), dtype=np.float32)
        buf_rew = np.zeros((steps_per_rollout, n_envs), dtype=np.float32)
        buf_done = np.zeros((steps_per_rollout, n_envs), dtype=np.float32)

        for t in range(steps_per_rollout):
            logits1, val1, _ = forward(weights, obs1)
            probs1, lp1 = masked_softmax_logprobs(logits1, mask1)
            acts1 = sample_actions(probs1, mask1, rng)

            if stage_name == "SelfPlay":
                logits2, _, _ = forward(opp_snap, obs2)
                probs2, _ = masked_softmax_logprobs(logits2, mask2)
                acts2 = sample_actions(probs2, mask2, rng)
            else:
                acts2 = None

            buf_obs[t] = obs1
            buf_mask[t] = mask1
            buf_act[t] = acts1
            buf_logp[t] = lp1[np.arange(n_envs), acts1]
            buf_val[t] = val1

            obs1, mask1, obs2, mask2, rew, dones, _ = env.step(acts1, acts2)
            buf_rew[t] = rew
            buf_done[t] = dones.astype(np.float32)
            total_env_steps += n_envs

        _, next_val, _ = forward(weights, obs1)
        adv = np.zeros((steps_per_rollout, n_envs), dtype=np.float32)
        last_gae = np.zeros(n_envs, dtype=np.float32)
        for t in reversed(range(steps_per_rollout)):
            non_term = 1.0 - buf_done[t]
            nv = next_val if t == steps_per_rollout - 1 else buf_val[t + 1]
            delta = buf_rew[t] + gamma * nv * non_term - buf_val[t]
            last_gae = delta + gamma * lam * non_term * last_gae
            adv[t] = last_gae
        ret = adv + buf_val

        # Flatten batch
        b_size = steps_per_rollout * n_envs
        f_obs = buf_obs.reshape(b_size, env.obs_dim)
        f_mask = buf_mask.reshape(b_size, env.num_actions)
        f_act = buf_act.reshape(b_size)
        f_old_lp = buf_logp.reshape(b_size)
        f_adv = adv.reshape(b_size)
        f_ret = np.clip(ret.reshape(b_size), -1.0, 1.0)
        f_adv = (f_adv - f_adv.mean()) / (f_adv.std() + 1e-8)

        idx = np.arange(b_size)
        mb = min(args.minibatch_size, b_size)
        last_vloss = 0.0
        last_ent = 0.0

        for _ in range(args.epochs):
            rng.shuffle(idx)
            for start in range(0, b_size, mb):
                b = idx[start : start + mb]
                m_len = float(len(b))
                mb_obs = f_obs[b]
                mb_mask = f_mask[b]
                mb_act = f_act[b]
                mb_adv = f_adv[b]
                mb_ret = f_ret[b]
                mb_old_lp = f_old_lp[b]

                logits, val, cache = forward(weights, mb_obs)
                probs, lp = masked_softmax_logprobs(logits, mb_mask)
                new_lp = lp[np.arange(len(b)), mb_act]

                ratio = np.exp(np.clip(new_lp - mb_old_lp, -10.0, 10.0))
                unclipped = ratio * mb_adv
                clipped_ratio = np.clip(ratio, 1.0 - clip_eps, 1.0 + clip_eps)
                clipped = clipped_ratio * mb_adv
                use_unclipped = unclipped <= clipped

                # d(-min(u, c))/d(new_lp)
                d_new_lp = np.where(
                    use_unclipped | ((ratio >= 1.0 - clip_eps) & (ratio <= 1.0 + clip_eps)),
                    -ratio * mb_adv / m_len,
                    0.0,
                )

                # Entropy H = -sum(p * lp) over valid actions; d(-ent_coef * H)/d(logits)
                valid = mb_mask > 0
                safe_lp = np.where(valid & (probs > 1e-12), lp, 0.0)
                ent = -np.sum(probs * safe_lp, axis=-1)
                last_ent = float(np.mean(ent))
                # d(-H)/d(logits_j) = p_j * (lp_j + H)
                d_ent_logits = ent_coef * probs * (safe_lp + ent[:, None]) / m_len

                one_hot = np.zeros_like(probs)
                one_hot[np.arange(len(b)), mb_act] = 1.0
                d_pg_logits = d_new_lp[:, None] * (one_hot - probs)
                d_logits = np.where(valid, d_pg_logits + d_ent_logits, 0.0)

                # Value loss = vf_coef * 0.5 * mean((val - mb_ret)^2)
                v_diff = val - mb_ret
                last_vloss = float(0.5 * np.mean(v_diff * v_diff))
                d_val = (vf_coef * v_diff / m_len)[:, None]
                d_v_raw = d_val * (1.0 - val[:, None] ** 2)

                # Backprop
                h2 = cache["h2"]
                h1 = cache["h1"]
                g_wp = d_logits.T @ h2
                g_bp = np.sum(d_logits, axis=0)
                g_wv = d_v_raw.T @ h2
                g_bv = np.sum(d_v_raw, axis=0)

                d_h2 = d_logits @ weights["wp"] + d_v_raw @ weights["wv"]
                d_z2 = d_h2 * (cache["z2"] > 0)
                g_w2 = d_z2.T @ h1
                g_b2 = np.sum(d_z2, axis=0)

                d_h1 = d_z2 @ weights["w2"]
                d_z1 = d_h1 * (cache["z1"] > 0)
                g_w1 = d_z1.T @ mb_obs
                g_b1 = np.sum(d_z1, axis=0)

                grads = {
                    "w1": g_w1,
                    "b1": g_b1,
                    "w2": g_w2,
                    "b2": g_b2,
                    "wp": g_wp,
                    "bp": g_bp,
                    "wv": g_wv,
                    "bv": g_bv,
                }
                opt.step(weights, grads)

        if upd % 10 == 0:
            snapshot_pool.append({k: v.copy() for k, v in weights.items()})
            if len(snapshot_pool) > 12:
                snapshot_pool.pop(1)

        if upd % args.eval_interval == 0 or upd == args.updates:
            wr_rand, n_rand = evaluate_vs(weights, VecRocoEnv.OPP_RANDOM, seed=args.seed + 101)
            wr_heur, n_heur = evaluate_vs(weights, VecRocoEnv.OPP_HEURISTIC, seed=args.seed + 202)
            combo_score = 0.30 * wr_rand + 0.70 * wr_heur
            elapsed = time.perf_counter() - t_start
            sps = total_env_steps / max(elapsed, 1e-6)
            print(
                f"[Upd {upd:3d}/{args.updates} | {stage_name:9s}] "
                f"vsRand={wr_rand*100:5.1f}%({n_rand}) vsHeur={wr_heur*100:5.1f}%({n_heur}) "
                f"vLoss={last_vloss:.3f} ent={last_ent:.3f} ({sps:.0f} steps/s)",
                flush=True,
            )
            best_vs_rand = max(best_vs_rand, float(wr_rand))
            best_vs_heur = max(best_vs_heur, float(wr_heur))
            if combo_score >= best_score:
                best_score = combo_score
                best_weights = {k: v.copy() for k, v in weights.items()}
            history.append(
                {
                    "update": upd,
                    "stage": stage_name,
                    "total_steps": int(total_env_steps),
                    "vs_random_wr": round(float(wr_rand), 4),
                    "vs_random_games": int(n_rand),
                    "vs_heuristic_wr": round(float(wr_heur), 4),
                    "vs_heuristic_games": int(n_heur),
                    "value_loss": round(float(last_vloss), 4),
                    "entropy": round(float(last_ent), 4),
                    "steps_per_sec": round(float(sps), 1),
                }
            )
            write_telemetry(history_path, public_path, build_meta("running", upd, elapsed), history)

    env.close()
    save_json_checkpoint(
        best_weights,
        json_path,
        metadata={
            "updates": args.updates,
            "envs": args.envs,
            "best_combo_score": round(best_score, 4),
        },
    )
    export_mlp_onnx(best_weights, onnx_path)
    elapsed_final = time.perf_counter() - t_start
    write_telemetry(
        history_path,
        public_path,
        build_meta("completed", args.updates, elapsed_final),
        history,
    )
    print(f"Saved best model -> {json_path} & {onnx_path} (best_score={best_score:.3f})", flush=True)


def main() -> None:
    p = argparse.ArgumentParser(description="Train Self-Play PPO for Roco PVP")
    p.add_argument("--envs", type=int, default=32)
    p.add_argument("--rollout-steps", type=int, default=64)
    p.add_argument("--updates", type=int, default=120)
    p.add_argument("--epochs", type=int, default=4)
    p.add_argument("--minibatch-size", type=int, default=512)
    p.add_argument("--hidden", type=int, default=128)
    p.add_argument("--lr", type=float, default=4e-4)
    p.add_argument("--eval-interval", type=int, default=15)
    p.add_argument("--seed", type=int, default=42)
    p.add_argument("--history-out", default=str(ROOT / "data" / "models" / "training_history.json"))
    p.add_argument("--public-out", default=str(ROOT / "public" / "rl_dashboard_data.json"))
    args = p.parse_args()
    train(args)


if __name__ == "__main__":
    main()

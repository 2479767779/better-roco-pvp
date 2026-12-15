"""Vectorized ctypes Python wrapper around the Rust `roco_sim` C-ABI engine."""

from __future__ import annotations

import ctypes
import os
import sys
import time
from pathlib import Path
import numpy as np

ROOT = Path(__file__).resolve().parents[1]


def _find_library() -> Path:
    if sys.platform == "win32":
        candidates = [
            ROOT / "roco-sim" / "target" / "release" / "roco_sim.dll",
            ROOT / "roco-sim" / "target" / "debug" / "roco_sim.dll",
        ]
    elif sys.platform == "darwin":
        candidates = [
            ROOT / "roco-sim" / "target" / "release" / "libroco_sim.dylib",
            ROOT / "roco-sim" / "target" / "debug" / "libroco_sim.dylib",
        ]
    else:
        candidates = [
            ROOT / "roco-sim" / "target" / "release" / "libroco_sim.so",
            ROOT / "roco-sim" / "target" / "debug" / "libroco_sim.so",
        ]
    for p in candidates:
        if p.exists():
            return p
    raise FileNotFoundError(
        f"Could not find compiled roco_sim library in {[str(c) for c in candidates]}. "
        "Run: cargo build --manifest-path roco-sim/Cargo.toml --release"
    )


def _load_lib() -> ctypes.CDLL:
    lib_path = _find_library()
    if sys.platform == "win32" and hasattr(os, "add_dll_directory"):
        os.add_dll_directory(str(lib_path.parent))
        mingw_bin = Path(r"D:\msys64\mingw64\bin")
        if mingw_bin.exists():
            os.add_dll_directory(str(mingw_bin))
    lib = ctypes.CDLL(str(lib_path))

    lib.roco_obs_dim.restype = ctypes.c_size_t
    lib.roco_num_actions.restype = ctypes.c_size_t

    lib.roco_vec_new.argtypes = [
        ctypes.c_char_p,
        ctypes.c_size_t,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_uint64,
    ]
    lib.roco_vec_new.restype = ctypes.c_void_p

    lib.roco_vec_free.argtypes = [ctypes.c_void_p]
    lib.roco_vec_free.restype = None

    lib.roco_vec_set_opp_mode.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    lib.roco_vec_set_opp_mode.restype = None

    lib.roco_vec_set_team_mode.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    lib.roco_vec_set_team_mode.restype = None

    lib.roco_vec_set_custom_matchup_json.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
    lib.roco_vec_set_custom_matchup_json.restype = ctypes.c_int

    lib.roco_vec_reset.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_float),
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_float),
        ctypes.POINTER(ctypes.c_uint8),
    ]
    lib.roco_vec_reset.restype = None

    lib.roco_vec_step.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_float),
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_float),
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_float),
        ctypes.POINTER(ctypes.c_uint8),
        ctypes.POINTER(ctypes.c_int8),
    ]
    lib.roco_vec_step.restype = None
    return lib


class VecRocoEnv:
    """High-throughput vectorized 6v6 Roco Kingdom: World simulator."""

    OPP_SELFPLAY = 0
    OPP_RANDOM = 1
    OPP_HEURISTIC = 2
    OPP_SEARCH = 3

    TEAM_MIRROR = 0
    TEAM_META = 1
    TEAM_RANDOM = 2
    TEAM_MIXED = 3
    TEAM_CUSTOM = 4
    TEAM_CUSTOM_MIXED = 5

    TEAM_MODE_MAP = {
        "mirror": TEAM_MIRROR,
        "meta": TEAM_META,
        "random": TEAM_RANDOM,
        "mixed": TEAM_MIXED,
        "custom": TEAM_CUSTOM,
        "custom_mixed": TEAM_CUSTOM_MIXED,
    }

    def __init__(
        self,
        num_envs: int = 32,
        team_mode: int | str = TEAM_RANDOM,
        opp_mode: int = OPP_RANDOM,
        seed: int = 42,
        data_dir: str | Path | None = None,
        matchup_json: str | dict | None = None,
    ) -> None:
        self._lib = _load_lib()
        self.num_envs = int(num_envs)
        self.obs_dim = int(self._lib.roco_obs_dim())
        self.num_actions = int(self._lib.roco_num_actions())

        if isinstance(team_mode, str):
            resolved_mode = self.TEAM_MODE_MAP.get(team_mode, self.TEAM_RANDOM)
        else:
            resolved_mode = int(team_mode)

        d_dir = str(data_dir or (ROOT / "data")).encode("utf-8")
        self._handle = self._lib.roco_vec_new(
            d_dir, self.num_envs, resolved_mode, int(opp_mode), int(seed)
        )
        if not self._handle:
            raise RuntimeError(f"roco_vec_new failed (data_dir={d_dir.decode()})")

        if matchup_json is not None:
            self.set_custom_matchup(matchup_json)

        self.obs_p1 = np.zeros((self.num_envs, self.obs_dim), dtype=np.float32)
        self.mask_p1 = np.zeros((self.num_envs, self.num_actions), dtype=np.uint8)
        self.obs_p2 = np.zeros((self.num_envs, self.obs_dim), dtype=np.float32)
        self.mask_p2 = np.zeros((self.num_envs, self.num_actions), dtype=np.uint8)
        self.rew_p1 = np.zeros(self.num_envs, dtype=np.float32)
        self.dones = np.zeros(self.num_envs, dtype=np.uint8)
        self.winners = np.zeros(self.num_envs, dtype=np.int8)

    def __enter__(self) -> "VecRocoEnv":
        return self

    def __exit__(self, *args: object) -> None:
        self.close()

    def close(self) -> None:
        if getattr(self, "_handle", None):
            self._lib.roco_vec_free(self._handle)
            self._handle = None

    def __del__(self) -> None:
        self.close()

    def set_opp_mode(self, opp_mode: int) -> None:
        self._lib.roco_vec_set_opp_mode(self._handle, int(opp_mode))

    def set_team_mode(self, team_mode: int | str) -> None:
        resolved = self.TEAM_MODE_MAP.get(team_mode, self.TEAM_RANDOM) if isinstance(team_mode, str) else int(team_mode)
        self._lib.roco_vec_set_team_mode(self._handle, resolved)

    def set_custom_matchup(self, cfg: dict | str | None) -> bool:
        if cfg is None:
            return bool(self._lib.roco_vec_set_custom_matchup_json(self._handle, None))
        if isinstance(cfg, dict):
            import json
            raw = json.dumps(cfg, ensure_ascii=False)
        else:
            raw = str(cfg)
        return bool(self._lib.roco_vec_set_custom_matchup_json(self._handle, raw.encode("utf-8")))

    def reset(self) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        self._lib.roco_vec_reset(
            self._handle,
            self.obs_p1.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
            self.mask_p1.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
            self.obs_p2.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
            self.mask_p2.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
        )
        return (
            self.obs_p1.copy(),
            self.mask_p1.copy(),
            self.obs_p2.copy(),
            self.mask_p2.copy(),
        )

    def step(
        self,
        actions_p1: np.ndarray,
        actions_p2: np.ndarray | None = None,
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        a1 = np.ascontiguousarray(actions_p1, dtype=np.uint8)
        if actions_p2 is not None:
            a2 = np.ascontiguousarray(actions_p2, dtype=np.uint8)
            a2_ptr = a2.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8))
        else:
            a2_ptr = ctypes.POINTER(ctypes.c_uint8)()

        self._lib.roco_vec_step(
            self._handle,
            a1.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
            a2_ptr,
            self.obs_p1.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
            self.mask_p1.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
            self.obs_p2.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
            self.mask_p2.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
            self.rew_p1.ctypes.data_as(ctypes.POINTER(ctypes.c_float)),
            self.dones.ctypes.data_as(ctypes.POINTER(ctypes.c_uint8)),
            self.winners.ctypes.data_as(ctypes.POINTER(ctypes.c_int8)),
        )
        return (
            self.obs_p1.copy(),
            self.mask_p1.copy(),
            self.obs_p2.copy(),
            self.mask_p2.copy(),
            self.rew_p1.copy(),
            self.dones.copy(),
            self.winners.copy(),
        )


if __name__ == "__main__":
    rng = np.random.default_rng(42)
    with VecRocoEnv(num_envs=32, team_mode=VecRocoEnv.TEAM_MIXED, opp_mode=VecRocoEnv.OPP_RANDOM) as env:
        obs1, mask1, obs2, mask2 = env.reset()
        assert obs1.shape == (32, env.obs_dim)
        assert mask1.shape == (32, env.num_actions)
        assert np.all(mask1.sum(axis=1) >= 1)
        assert np.all(np.isfinite(obs1))

        episodes = 0
        t0 = time.perf_counter()
        steps = 500
        for _ in range(steps):
            probs = mask1.astype(np.float64)
            probs /= probs.sum(axis=1, keepdims=True)
            acts = np.array([rng.choice(env.num_actions, p=p) for p in probs], dtype=np.uint8)
            obs1, mask1, obs2, mask2, rew, dones, winners = env.step(acts)
            assert np.all(np.isfinite(obs1))
            assert np.all(mask1.sum(axis=1) >= 1)
            episodes += int(dones.sum())
        dt = time.perf_counter() - t0
        total_env_steps = 32 * steps
        print(
            f"VecRocoEnv OK: obs_dim={env.obs_dim}, num_actions={env.num_actions}, "
            f"steps={total_env_steps}, episodes={episodes}, speed={total_env_steps/dt:.1f} env-steps/s"
        )

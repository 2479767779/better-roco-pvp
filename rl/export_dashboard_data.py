"""Run Rust arena benchmarks + trace replays and assemble public/rl_dashboard_data.json."""

from __future__ import annotations

import datetime as dt
import json
import os
import re
import sqlite3
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ARENA_EXE = ROOT / "roco-sim" / "target" / "release" / "arena.exe"
DB_PATH = ROOT / "data" / "roco_world.db"
SYNC_SUMMARY = ROOT / "data" / "models" / "db_sync_summary.json"
HISTORY_JSON = ROOT / "data" / "models" / "training_history.json"
ONNX_PATH = ROOT / "data" / "models" / "pvp_policy_value.onnx"
JSON_MODEL_PATH = ROOT / "data" / "models" / "pvp_policy_value.json"
OUT_JSON = ROOT / "data" / "models" / "rl_dashboard_data.json"


def _arena_env() -> dict[str, str]:
    env = os.environ.copy()
    mingw = r"D:\msys64\mingw64\bin"
    if Path(mingw).exists() and mingw not in env.get("PATH", ""):
        env["PATH"] = f"{mingw};{env.get('PATH', '')}"
    return env


def run_arena(args: list[str]) -> str:
    if not ARENA_EXE.exists():
        raise FileNotFoundError(
            f"arena.exe not found at {ARENA_EXE}. Run: cargo build --manifest-path roco-sim/Cargo.toml --release"
        )
    res = subprocess.run(
        [str(ARENA_EXE), *args],
        cwd=str(ROOT),
        env=_arena_env(),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=True,
    )
    return res.stdout


def parse_arena_summary(out: str, p1_kind: str, p2_kind: str, mode: str, games: int) -> dict:
    p1_m = re.search(r"P1 \[([^\]]+)\]\s*:\s*(\d+)\s*wins\s*\(([\d.]+)%\)", out)
    p2_m = re.search(r"P2 \[([^\]]+)\]\s*:\s*(\d+)\s*wins\s*\(([\d.]+)%\)", out)
    dr_m = re.search(r"Draws\s*:\s*(\d+)", out)
    turns_m = re.search(r"Avg turns:\s*([\d.]+)", out)
    sps_m = re.search(r"([\d.]+)\s*steps/s", out)

    return {
        "p1_kind": p1_kind,
        "p2_kind": p2_kind,
        "p1_name": p1_m.group(1) if p1_m else p1_kind,
        "p2_name": p2_m.group(1) if p2_m else p2_kind,
        "mode": mode,
        "games": games,
        "p1_wins": int(p1_m.group(2)) if p1_m else 0,
        "p1_winrate": float(p1_m.group(3)) if p1_m else 0.0,
        "p2_wins": int(p2_m.group(2)) if p2_m else 0,
        "draws": int(dr_m.group(1)) if dr_m else 0,
        "avg_turns": float(turns_m.group(1)) if turns_m else 0.0,
        "steps_per_sec": float(sps_m.group(1)) if sps_m else 0.0,
    }


def parse_trace(out: str, title: str, mode: str) -> dict:
    match_m = re.search(r"Match 0:\s*(.+?)\s*vs\s*(.+?)\s*\(", out)
    p1_name = match_m.group(1).strip() if match_m else "P1"
    p2_name = match_m.group(2).strip() if match_m else "P2"

    p1_magic = "愿力强化"
    p2_magic = "愿力强化"
    p1_lineup: list[str] = []
    p2_lineup: list[str] = []

    turns: list[dict] = []
    current_turn: dict | None = None
    winner = "DRAW"

    for raw_line in out.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        l1_m = re.match(r"P1 Lineup \[([^\]]+)\]:\s*(.+)", line)
        if l1_m:
            p1_magic = l1_m.group(1).strip()
            p1_lineup = [x.strip() for x in l1_m.group(2).split("|") if x.strip()]
            continue
        l2_m = re.match(r"P2 Lineup \[([^\]]+)\]:\s*(.+)", line)
        if l2_m:
            p2_magic = l2_m.group(1).strip()
            p2_lineup = [x.strip() for x in l2_m.group(2).split("|") if x.strip()]
            continue
        t_m = re.match(r"---\s*Turn\s+(\d+)\s*---", line)
        if t_m:
            if current_turn is not None:
                turns.append(current_turn)
            current_turn = {"turn": int(t_m.group(1)), "events": []}
            continue
        w_m = re.match(r"===\s*WINNER:\s*(\w+)\s*===", line)
        if w_m:
            winner = w_m.group(1)
            if current_turn is not None:
                current_turn["events"].append(line)
            continue
        if line.startswith("=== DRAW"):
            winner = "DRAW"
            if current_turn is not None:
                current_turn["events"].append(line)
            continue
        if current_turn is not None and line.startswith("["):
            current_turn["events"].append(line)

    if current_turn is not None:
        turns.append(current_turn)

    return {
        "title": title,
        "p1_name": p1_name,
        "p2_name": p2_name,
        "p1_magic": p1_magic,
        "p2_magic": p2_magic,
        "p1_lineup": p1_lineup,
        "p2_lineup": p2_lineup,
        "mode": mode,
        "winner": winner,
        "total_turns": len(turns),
        "turns": turns,
    }


def load_db_stats() -> dict:
    if SYNC_SUMMARY.exists():
        try:
            return json.loads(SYNC_SUMMARY.read_text(encoding="utf-8"))
        except Exception:
            pass
    if not DB_PATH.exists():
        return {}
    c = sqlite3.connect(str(DB_PATH)).cursor()
    total_pets = c.execute("SELECT COUNT(*) FROM pets").fetchone()[0]
    placeholder = c.execute(
        "SELECT COUNT(*) FROM pets WHERE hp=105 AND atk=95 AND matk=95 AND def=85 AND mdef=85 AND spd=95"
    ).fetchone()[0]
    return {
        "total_pets": total_pets,
        "real_stats_pets": total_pets - placeholder,
        "placeholder_pets": placeholder,
        "total_skills": c.execute("SELECT COUNT(*) FROM skills").fetchone()[0],
        "total_learnsets": c.execute("SELECT COUNT(*) FROM pet_skills").fetchone()[0],
        "learnset_pets": c.execute("SELECT COUNT(DISTINCT pet_name) FROM pet_skills").fetchone()[0],
        "total_abilities": c.execute("SELECT COUNT(*) FROM abilities").fetchone()[0],
        "by_source": dict(c.execute("SELECT source, COUNT(*) FROM pets GROUP BY source").fetchall()),
        "synced_at": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
    }


def main() -> None:
    if HISTORY_JSON.exists():
        hist_payload = json.loads(HISTORY_JSON.read_text(encoding="utf-8"))
    else:
        hist_payload = {"meta": {"status": "idle"}, "history": []}

    meta = hist_payload.get("meta", {})
    meta["onnx_bytes"] = ONNX_PATH.stat().st_size if ONNX_PATH.exists() else 0
    meta["json_bytes"] = JSON_MODEL_PATH.stat().st_size if JSON_MODEL_PATH.exists() else 0

    benchmark_specs = [
        ("neural", "random", "random", 50, 42),
        ("neural", "heuristic", "random", 50, 42),
        ("mcts", "heuristic", "random", 40, 42),
        ("neural_mcts", "heuristic", "random", 20, 42),
        ("neural", "heuristic", "mirror", 40, 42),
        ("heuristic", "random", "random", 100, 42),
    ]

    benchmarks = []
    for p1, p2, mode, games, seed in benchmark_specs:
        print(f"Benchmarking {p1} vs {p2} ({mode}, {games} games)...", flush=True)
        out = run_arena(["--games", str(games), "--mode", mode, "--p1", p1, "--p2", p2, "--seed", str(seed)])
        benchmarks.append(parse_arena_summary(out, p1, p2, mode, games))

    trace_seed = int(time.time()) & 0x7FFFFFFF
    trace_specs = [
        ("NeuralAgent(PPO) vs HeuristicAgent · 全随机 6v6 对局", "neural", "heuristic", "random", trace_seed),
        ("ISMctsAgent vs HeuristicAgent · 主流天梯对局", "mcts", "heuristic", "meta", trace_seed + 1),
    ]
    traces = []
    for title, p1, p2, mode, seed in trace_specs:
        print(f"Capturing trace: {title}...", flush=True)
        out = run_arena(["--games", "1", "--mode", mode, "--p1", p1, "--p2", p2, "--seed", str(seed), "--trace"])
        traces.append(parse_trace(out, title, mode))

    report = {
        "meta": meta,
        "history": hist_payload.get("history", []),
        "db_stats": load_db_stats(),
        "arena_benchmarks": benchmarks,
        "traces": traces,
        "generated_at": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
    }

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    tmp_out = OUT_JSON.with_name(f"{OUT_JSON.name}.{os.getpid()}.tmp")
    tmp_out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    for attempt in range(5):
        try:
            os.replace(tmp_out, OUT_JSON)
            break
        except (PermissionError, OSError):
            if attempt == 4:
                raise
            time.sleep(0.03)
    print(f"Exported RL dashboard report -> {OUT_JSON} ({OUT_JSON.stat().st_size / 1024.0:.1f} KB)")


if __name__ == "__main__":
    main()

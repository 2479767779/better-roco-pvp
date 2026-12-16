"""Lightweight local HTTP server (port 8765) for RL Studio, custom matchups, instant arena battles, & PPO training."""

from __future__ import annotations

import datetime as dt
import json
import mimetypes
import os
import sqlite3
import subprocess
import sys
import threading
import time
from collections import deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
if str(Path(__file__).resolve().parent) not in sys.path:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from export_dashboard_data import ARENA_EXE, _arena_env, parse_trace

PUBLIC_REPORT = ROOT / "data" / "models" / "rl_dashboard_data.json"
TRAIN_SCRIPT = ROOT / "rl" / "train_ppo.py"
EXPORT_SCRIPT = ROOT / "rl" / "export_dashboard_data.py"
DB_PATH = ROOT / "data" / "roco_world.db"
USER_TEAM_PATH = ROOT / "data" / "user_team.json"
META_TEAMS_PATH = ROOT / "data" / "meta_teams.json"
CUSTOM_MATCHUP_PATH = ROOT / "data" / "models" / "custom_matchup.json"
STUDIO_TEAMS_PATH = ROOT / "data" / "models" / "studio_teams.json"
EXP_BUFFER_PATH = ROOT / "data" / "models" / "match_experience.jsonl"
EXP_META_PATH = ROOT / "data" / "models" / "experience_matches.json"
CHECKPOINTS_DIR = ROOT / "data" / "models" / "checkpoints"
MODEL_JSON_PATH = ROOT / "data" / "models" / "pvp_policy_value.json"
STUDIO_DIST = ROOT / "rl-studio" / "dist"

ALLOWED_TEAM_MODES = {"random", "custom_mixed", "custom", "mixed", "meta", "mirror"}
NATURES = ["胆小", "保守", "爽朗", "固执", "大胆", "淘气", "温和", "慎重", "平衡"]
_EXP_LOCK = threading.Lock()

BOSS_EVOLVE_MAP = {
    "迪莫": "圣光迪莫",
    "魔力猫": "叶冕魔力猫",
    "火神": "烈火战神",
    "水灵": "圣水守护",
    "鸭吉吉": "鸭吉吉国王",
    "岚鸟": "霜翼领主",
    "晶石蜗": "钻石蜗",
    "音速犬": "风暴战犬",
    "千棘盔": "千棘海针",
    "幽影树": "幻影荆棘",
    "蹦蹦花": "蹦蹦果",
    "花魁蜂后": "女王蜂",
    "彩蝶鲨": "神谕鲨",
    "奇丽花": "奇丽果",
    "布克棱岩": "迷嶂布莱克",
    "恶魔狼": "恶魔狼王",
    "仪式巨像": "祭礼巨像",
    "白金独角兽": "彩虹独角兽",
    "雪影娃娃": "雪影冰灵",
    "爵士鹿": "波普鹿",
    "梦想三三": "奇梦咪",
    "伊兰亚龙": "伊兰龙",
    "棋骑士": "棋契陛下",
    "棋齐垒": "棋契陛下",
    "棋祈督": "棋契陛下",
    "棋绮后": "棋契陛下",
    "圣剑-X": "圣剑骑士",
}
BOSS_FORM_NAMES = set(BOSS_EVOLVE_MAP.values()) | {"迷障布莱克", "超能阿布"}


def _base_prefix(name: str) -> str:
    s = (name or "").strip()
    for sep in ("（", "("):
        if sep in s:
            s = s.split(sep, 1)[0].strip()
    return s

BUILTIN_PRESETS = [
    {
        "id": "builtin_meta_a",
        "name": "主流天梯 A · 鸭吉吉体系",
        "magic": "愿力强化",
        "builtin": True,
        "team": [
            {"pet_name": "鸭吉吉", "nature": "胆小", "ivs": ["hp", "matk", "spd"], "skills": ["音波弹", "热身运动", "羽翼庇护", "快速移动"], "bloodline": "翼"},
            {"pet_name": "贝古斯", "nature": "淘气", "ivs": ["hp", "def", "atk"], "skills": ["固守反击", "当头棒喝", "怨念", "热身运动"], "bloodline": "地"},
            {"pet_name": "星光熠熠", "nature": "胆小", "ivs": ["hp", "matk", "spd"], "skills": ["雷暴", "快速移动", "羽翼庇护", "星陨降临"], "bloodline": "电"},
            {"pet_name": "恶魔狼", "nature": "爽朗", "ivs": ["hp", "atk", "spd"], "skills": ["暗影突袭", "冰霜利爪", "快速移动", "当头棒喝"], "bloodline": "恶"},
            {"pet_name": "卡瓦重", "nature": "淘气", "ivs": ["hp", "def", "mdef"], "skills": ["速冻印记", "水柱喷射", "固守反击", "冰霜利爪"], "bloodline": "水"},
            {"pet_name": "烈火战神", "nature": "保守", "ivs": ["hp", "matk", "spd"], "skills": ["爆裂火球", "炽热冲锋", "热身运动", "固守反击"], "bloodline": "火"},
        ],
    },
    {
        "id": "builtin_meta_b",
        "name": "主流天梯 B · 音速犬体系",
        "magic": "愿力强化",
        "builtin": True,
        "team": [
            {"pet_name": "音速犬", "nature": "爽朗", "ivs": ["hp", "atk", "spd"], "skills": ["当头棒喝", "炽热冲锋", "快速移动", "固守反击"], "bloodline": "火"},
            {"pet_name": "丽莎布布", "nature": "温和", "ivs": ["hp", "matk", "mdef"], "skills": ["光能聚集", "光合作用", "盛开", "防御"], "bloodline": "草"},
            {"pet_name": "奇丽花", "nature": "保守", "ivs": ["hp", "matk", "mdef"], "skills": ["光能聚集", "毒针", "棘刺", "怨念"], "bloodline": "草"},
            {"pet_name": "古卷执政官", "nature": "胆小", "ivs": ["hp", "matk", "spd"], "skills": ["星陨降临", "无畏之心", "摇篮曲", "空间压迫"], "bloodline": "幻"},
            {"pet_name": "锤头怪", "nature": "固执", "ivs": ["hp", "atk", "def"], "skills": ["截拳", "防反", "鸣沙陷阱", "飞踢"], "bloodline": "武"},
            {"pet_name": "海枝枝", "nature": "胆小", "ivs": ["hp", "matk", "spd"], "skills": ["水柱喷射", "泡沫幻影", "极速冷冻", "水星水"], "bloodline": "水"},
        ],
    },
]

_CATALOG_CACHE: dict | None = None


def _atomic_write_json(path: Path, payload: dict | list) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f"{path.name}.{os.getpid()}.{threading.get_ident()}.tmp")
    tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
    for attempt in range(5):
        try:
            os.replace(tmp, path)
            return
        except (PermissionError, OSError):
            if attempt == 4:
                raise
            time.sleep(0.03)


def _normalize_matchup(raw: dict | None) -> dict:
    raw = raw if isinstance(raw, dict) else {}

    def _norm_side(items: object) -> list[dict]:
        out: list[dict] = []
        if not isinstance(items, list):
            return out
        for slot in items[:6]:
            if not isinstance(slot, dict):
                continue
            pname = str(slot.get("pet_name", "")).strip()
            if not pname:
                continue
            ivs = [str(x).strip() for x in (slot.get("ivs") or []) if str(x).strip()][:3]
            skills = [str(x).strip() for x in (slot.get("skills") or []) if str(x).strip()][:4]
            out.append({
                "pet_name": pname,
                "nature": str(slot.get("nature") or "平衡").strip() or "平衡",
                "ivs": ivs or ["hp", "matk", "spd"],
                "skills": skills,
                "bloodline": str(slot.get("bloodline") or "").strip(),
            })
        return out

    m1 = "进化之力" if str(raw.get("p1_magic", "")).strip() == "进化之力" else "愿力强化"
    m2 = "进化之力" if str(raw.get("p2_magic", "")).strip() == "进化之力" else "愿力强化"
    return {
        "p1_team": _norm_side(raw.get("p1_team")),
        "p2_team": _norm_side(raw.get("p2_team")),
        "p1_magic": m1,
        "p2_magic": m2,
    }


def _load_saved_presets() -> list[dict]:
    presets: list[dict] = []
    if META_TEAMS_PATH.exists():
        try:
            meta_items = json.loads(META_TEAMS_PATH.read_text(encoding="utf-8"))
            if isinstance(meta_items, list):
                for idx, item in enumerate(meta_items):
                    if not isinstance(item, dict):
                        continue
                    slots = item.get("slots") or []
                    if not isinstance(slots, list) or not slots:
                        continue
                    tier = str(item.get("tier") or "S5").strip()
                    tname = str(item.get("name") or f"S5 热门阵容 {idx + 1}").strip()
                    presets.append({
                        "id": f"meta_{item.get('id') or idx}",
                        "name": f"[{tier}] {tname}",
                        "magic": "进化之力" if any(bool(s.get("is_boss_form")) for s in slots if isinstance(s, dict)) else "愿力强化",
                        "builtin": True,
                        "team": [
                            {
                                "pet_name": str(s.get("pet_name", "")).strip(),
                                "nature": str(s.get("nature", "平衡")).split("（")[0].split("(")[0].strip() or "平衡",
                                "ivs": list(s.get("ivs") or ["hp", "matk", "spd"])[:3],
                                "skills": list(s.get("skills") or [])[:4],
                                "bloodline": str(s.get("bloodline") or "").strip(),
                            }
                            for s in slots[:6]
                            if isinstance(s, dict) and str(s.get("pet_name", "")).strip()
                        ],
                    })
        except Exception:
            pass

    presets.extend(BUILTIN_PRESETS)
    if USER_TEAM_PATH.exists():
        try:
            ut = json.loads(USER_TEAM_PATH.read_text(encoding="utf-8"))
            slots = ut.get("slots") or []
            if isinstance(slots, list) and slots:
                presets.append({
                    "id": "local_user_team",
                    "name": f"我的本地配队 · {ut.get('team_name', 'user_team')}",
                    "magic": "进化之力" if any(bool(s.get("is_boss_form")) for s in slots if isinstance(s, dict)) else "愿力强化",
                    "builtin": True,
                    "team": [
                        {
                            "pet_name": str(s.get("pet_name", "")).strip(),
                            "nature": str(s.get("nature", "平衡")).split("（")[0].strip() or "平衡",
                            "ivs": list(s.get("ivs") or ["hp", "matk", "spd"])[:3],
                            "skills": list(s.get("skills") or [])[:4],
                            "bloodline": str(s.get("bloodline") or "").strip(),
                        }
                        for s in slots[:6]
                        if isinstance(s, dict) and str(s.get("pet_name", "")).strip()
                    ],
                })
        except Exception:
            pass

    if STUDIO_TEAMS_PATH.exists():
        try:
            saved = json.loads(STUDIO_TEAMS_PATH.read_text(encoding="utf-8"))
            if isinstance(saved, list):
                for item in saved:
                    if isinstance(item, dict) and item.get("name") and isinstance(item.get("team"), list):
                        mag = "进化之力" if item.get("magic") == "进化之力" else "愿力强化"
                        presets.append({**item, "magic": mag, "builtin": False})
        except Exception:
            pass
    return presets


def load_catalog() -> dict:
    global _CATALOG_CACHE
    if _CATALOG_CACHE is None:
        if not DB_PATH.exists():
            return {"pets": [], "skills": {}, "natures": NATURES, "presets": _load_saved_presets()}
        conn = sqlite3.connect(str(DB_PATH))
        conn.row_factory = sqlite3.Row
        cur = conn.cursor()

        skills_dict: dict[str, dict] = {}
        for row in cur.execute(
            "SELECT name, skill_type, category, cost, power, priority, effect_summary FROM skills ORDER BY name"
        ):
            skills_dict[row["name"]] = {
                "name": row["name"],
                "type": row["skill_type"],
                "category": row["category"],
                "cost": int(row["cost"] or 0),
                "power": int(row["power"]) if row["power"] is not None else None,
                "priority": int(row["priority"] or 0),
                "effect_summary": row["effect_summary"] or "",
            }

        learnsets: dict[str, list[str]] = {}
        for row in cur.execute("SELECT pet_name, skill_name FROM pet_skills"):
            sname = row["skill_name"]
            if sname in skills_dict:
                learnsets.setdefault(row["pet_name"], []).append(sname)

        pets: list[dict] = []
        for row in cur.execute(
            "SELECT name, types_json, hp, atk, matk, def, mdef, spd, traits_json FROM pets"
        ):
            pname = row["name"]
            types = json.loads(row["types_json"] or '["普通"]')
            traits = json.loads(row["traits_json"] or "[]")
            hp = int(row["hp"] or 0)
            atk = int(row["atk"] or 0)
            matk = int(row["matk"] or 0)
            pdef = int(row["def"] or 0)
            mdef = int(row["mdef"] or 0)
            spd = int(row["spd"] or 0)
            total = hp + atk + matk + pdef + mdef + spd
            is_real = not (hp == 105 and atk == 95 and matk == 95 and pdef == 85 and mdef == 85 and spd == 95)
            ls = sorted(
                dict.fromkeys(learnsets.get(pname, [])),
                key=lambda s: (
                    1 if (skills_dict[s]["power"] or 0) > 0 and skills_dict[s]["type"] in types else 0,
                    skills_dict[s]["power"] or 0,
                    1 if skills_dict[s]["category"] in ("防御", "变化", "辅助") else 0,
                ),
                reverse=True,
            )
            default_skills = ls[:4] if len(ls) >= 4 else (ls + [k for k in ("防御", "音波弹", "快速移动", "当头棒喝") if k in skills_dict and k not in ls])[:4]
            bprefix = _base_prefix(pname)
            boss_form = BOSS_EVOLVE_MAP.get(bprefix)
            is_boss_form = bprefix in BOSS_FORM_NAMES
            can_boss = bool(boss_form or is_boss_form)
            pets.append({
                "name": pname,
                "types": types,
                "hp": hp,
                "atk": atk,
                "matk": matk,
                "def": pdef,
                "mdef": mdef,
                "spd": spd,
                "total": total,
                "is_real": is_real,
                "can_boss_evolve": can_boss,
                "boss_form": boss_form,
                "is_boss_form": is_boss_form,
                "traits": traits,
                "learnset": ls,
                "default_skills": default_skills,
            })

        pets.sort(key=lambda p: (len(p["learnset"]) >= 4, p["is_real"], p["total"], p["name"]), reverse=True)
        conn.close()
        _CATALOG_CACHE = {"pets": pets, "skills": skills_dict, "natures": NATURES}

    return {**_CATALOG_CACHE, "presets": _load_saved_presets()}


def _load_matchup_file() -> dict:
    if CUSTOM_MATCHUP_PATH.exists():
        try:
            return _normalize_matchup(json.loads(CUSTOM_MATCHUP_PATH.read_text(encoding="utf-8")))
        except Exception:
            pass
    return _normalize_matchup({})


def _append_exp_jsonl(tmp_path: Path, max_lines: int = 50000) -> tuple[int, int]:
    if not tmp_path.exists():
        return 0, 0
    new_lines = [
        ln.strip()
        for ln in tmp_path.read_text(encoding="utf-8", errors="replace").splitlines()
        if ln.strip()
    ]
    if not new_lines:
        return 0, 0
    win_added = 0
    for ln in new_lines:
        try:
            if float(json.loads(ln).get("outcome", -1.0)) >= 0.0:
                win_added += 1
        except Exception:
            pass
    with _EXP_LOCK:
        EXP_BUFFER_PATH.parent.mkdir(parents=True, exist_ok=True)
        existing: list[str] = []
        if EXP_BUFFER_PATH.exists():
            existing = [
                ln.strip()
                for ln in EXP_BUFFER_PATH.read_text(encoding="utf-8", errors="replace").splitlines()
                if ln.strip()
            ]
        combined = (existing + new_lines)[-max_lines:]
        tmp_dst = EXP_BUFFER_PATH.with_name(f"{EXP_BUFFER_PATH.name}.{os.getpid()}.tmp")
        tmp_dst.write_text("\n".join(combined) + "\n", encoding="utf-8")
        for attempt in range(5):
            try:
                os.replace(tmp_dst, EXP_BUFFER_PATH)
                break
            except (PermissionError, OSError):
                if attempt == 4:
                    raise
                time.sleep(0.03)
    return len(new_lines), win_added


def _record_match_meta(entry: dict) -> None:
    with _EXP_LOCK:
        items: list[dict] = []
        if EXP_META_PATH.exists():
            try:
                loaded = json.loads(EXP_META_PATH.read_text(encoding="utf-8"))
                if isinstance(loaded, list):
                    items = [x for x in loaded if isinstance(x, dict)]
            except Exception:
                items = []
        items.insert(0, entry)
        _atomic_write_json(EXP_META_PATH, items[:100])


def _get_exp_stats() -> dict:
    with _EXP_LOCK:
        total_steps = 0
        winner_steps = 0
        file_bytes = 0
        if EXP_BUFFER_PATH.exists():
            file_bytes = EXP_BUFFER_PATH.stat().st_size
            for ln in EXP_BUFFER_PATH.read_text(encoding="utf-8", errors="replace").splitlines():
                s = ln.strip()
                if not s:
                    continue
                total_steps += 1
                try:
                    if float(json.loads(s).get("outcome", -1.0)) >= 0.0:
                        winner_steps += 1
                except Exception:
                    pass
        matches: list[dict] = []
        if EXP_META_PATH.exists():
            try:
                loaded = json.loads(EXP_META_PATH.read_text(encoding="utf-8"))
                if isinstance(loaded, list):
                    matches = loaded
            except Exception:
                matches = []
        return {
            "total_steps": total_steps,
            "winner_steps": winner_steps,
            "file_bytes": file_bytes,
            "total_matches": sum(int(m.get("games", 1)) for m in matches),
            "recent_matches": matches[:15],
        }


def _list_checkpoints() -> dict:
    champion_meta: dict | None = None
    if MODEL_JSON_PATH.exists():
        try:
            raw = json.loads(MODEL_JSON_PATH.read_text(encoding="utf-8"))
            champion_meta = {
                "filename": MODEL_JSON_PATH.name,
                "size_bytes": MODEL_JSON_PATH.stat().st_size,
                "updated_at": dt.datetime.fromtimestamp(MODEL_JSON_PATH.stat().st_mtime).strftime("%Y-%m-%d %H:%M:%S"),
                "metadata": raw.get("metadata") or {},
            }
        except Exception:
            champion_meta = None

    items: list[dict] = []
    if CHECKPOINTS_DIR.exists():
        files = sorted(CHECKPOINTS_DIR.glob("ckpt_*.json"), key=lambda p: p.stat().st_mtime, reverse=True)
        for p in files[:12]:
            meta: dict = {}
            try:
                meta = json.loads(p.read_text(encoding="utf-8")).get("metadata") or {}
            except Exception:
                pass
            items.append({
                "filename": p.name,
                "size_bytes": p.stat().st_size,
                "updated_at": dt.datetime.fromtimestamp(p.stat().st_mtime).strftime("%Y-%m-%d %H:%M:%S"),
                "metadata": meta,
            })
    return {"champion": champion_meta, "checkpoints": items}


class TrainManager:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.proc: subprocess.Popen | None = None
        self.running = False
        self.logs: deque[str] = deque(maxlen=80)
        self._last_report: dict | None = None

    def start(self, params: dict) -> tuple[bool, str]:
        with self.lock:
            if self.running:
                return False, "Training is already running."

            updates = max(15, min(500, int(params.get("updates", 120))))
            envs = max(4, min(64, int(params.get("envs", 32))))
            rollout_steps = max(16, min(128, int(params.get("rollout_steps", 64))))
            lr = max(1e-5, min(5e-3, float(params.get("lr", 4e-4))))
            seed = int(params.get("seed", 42))
            team_mode = str(params.get("team_mode", "random")).strip()
            if team_mode not in ALLOWED_TEAM_MODES:
                team_mode = "random"
            resume = bool(params.get("resume", True))
            protect_champion = bool(params.get("protect_champion", True))
            use_experience = bool(params.get("use_experience", True))
            bc_weight = max(0.0, min(1.0, float(params.get("bc_weight", 0.20)))) if use_experience else 0.0
            eval_interval = max(5, min(30, updates // 10 if updates >= 50 else 5))

            matchup_arg: list[str] = []
            if isinstance(params.get("matchup"), dict):
                norm = _normalize_matchup(params["matchup"])
                _atomic_write_json(CUSTOM_MATCHUP_PATH, norm)
                matchup_arg = ["--matchup", str(CUSTOM_MATCHUP_PATH)]
            elif CUSTOM_MATCHUP_PATH.exists() and team_mode in ("custom", "custom_mixed"):
                matchup_arg = ["--matchup", str(CUSTOM_MATCHUP_PATH)]

            cmd = [
                sys.executable,
                str(TRAIN_SCRIPT),
                "--envs", str(envs),
                "--updates", str(updates),
                "--rollout-steps", str(rollout_steps),
                "--lr", str(lr),
                "--eval-interval", str(eval_interval),
                "--team-mode", team_mode,
                *matchup_arg,
                *(["--resume"] if resume else []),
                *(["--protect-champion"] if protect_champion else []),
                "--exp-buffer", str(EXP_BUFFER_PATH),
                "--bc-weight", str(bc_weight),
                "--seed", str(seed),
            ]
            self.logs.clear()
            self.logs.append(f"$ {' '.join(cmd)}")
            self.proc = subprocess.Popen(
                cmd,
                cwd=str(ROOT),
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.running = True
            t = threading.Thread(target=self._watch_proc, daemon=True)
            t.start()
            return True, (
                f"已启动训练 (mode={team_mode}, updates={updates}, resume={resume}, "
                f"protect={protect_champion}, bc_weight={bc_weight})"
            )

    def _watch_proc(self) -> None:
        proc = self.proc
        if proc and proc.stdout:
            for line in proc.stdout:
                self.logs.append(line.rstrip())
        rc = proc.wait() if proc else -1
        self.logs.append(f"[train_ppo exited with code {rc}]")
        if rc == 0 and EXPORT_SCRIPT.exists():
            self.logs.append("Refreshing arena benchmarks and battle traces...")
            exp = subprocess.run(
                [sys.executable, str(EXPORT_SCRIPT)],
                cwd=str(ROOT),
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if exp.returncode == 0:
                self.logs.append("Arena benchmarks updated.")
            else:
                self.logs.append(f"Benchmark export failed: {exp.stderr[:300]}")
        with self.lock:
            self.running = False
            self.proc = None

    def stop(self) -> tuple[bool, str]:
        with self.lock:
            if not self.running or self.proc is None:
                return False, "No active training process."
            self.proc.terminate()
            self.logs.append("[Training stopped by user]")
            return True, "Termination signal sent."

    def status(self) -> dict:
        with self.lock:
            return {
                "running": self.running,
                "pid": self.proc.pid if self.proc else None,
                "logs": list(self.logs),
            }

    def read_report(self) -> dict:
        loaded: dict | None = None
        if PUBLIC_REPORT.exists():
            for attempt in range(3):
                try:
                    raw = json.loads(PUBLIC_REPORT.read_text(encoding="utf-8"))
                    if isinstance(raw, dict) and isinstance(raw.get("meta"), dict):
                        loaded = raw
                        break
                except Exception:
                    pass
                if attempt < 2:
                    time.sleep(0.02)

        with self.lock:
            if loaded is not None:
                self._last_report = loaded
                report = dict(loaded)
            elif self._last_report is not None:
                report = dict(self._last_report)
            else:
                report = {}
            report["server"] = {
                "running": self.running,
                "pid": self.proc.pid if self.proc else None,
                "logs": list(self.logs),
            }
            return report


MANAGER = TrainManager()


class Handler(BaseHTTPRequestHandler):
    def _send_json(self, code: int, payload: dict | list) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _serve_static(self, req_path: str) -> bool:
        if not STUDIO_DIST.exists():
            return False
        rel = req_path.lstrip("/") or "index.html"
        target = (STUDIO_DIST / rel).resolve()
        if not str(target).startswith(str(STUDIO_DIST.resolve())) or not target.is_file():
            target = STUDIO_DIST / "index.html"
        if not target.is_file():
            return False
        ctype, _ = mimetypes.guess_type(str(target))
        data = target.read_bytes()
        self.send_response(200)
        self.send_header("Content-Type", ctype or "application/octet-stream")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        return True

    def do_OPTIONS(self) -> None:
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.end_headers()

    def do_GET(self) -> None:
        path = self.path.split("?")[0]
        if path == "/api/report":
            self._send_json(200, MANAGER.read_report())
            return
        if path == "/api/catalog":
            self._send_json(200, load_catalog())
            return
        if path == "/api/matchup":
            self._send_json(200, _load_matchup_file())
            return
        if path == "/api/experience":
            self._send_json(200, _get_exp_stats())
            return
        if path == "/api/checkpoints":
            self._send_json(200, _list_checkpoints())
            return
        if not path.startswith("/api/") and self._serve_static(path):
            return
        self._send_json(404, {"error": "Not found"})

    def do_POST(self) -> None:
        path = self.path.split("?")[0]
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length > 0 else b"{}"
        try:
            body = json.loads(raw.decode("utf-8"))
        except Exception:
            body = {}

        if path == "/api/train":
            ok, msg = MANAGER.start(body)
            self._send_json(200 if ok else 409, {"ok": ok, "message": msg, "server": MANAGER.status()})
            return
        if path == "/api/stop":
            ok, msg = MANAGER.stop()
            self._send_json(200 if ok else 400, {"ok": ok, "message": msg, "server": MANAGER.status()})
            return
        if path == "/api/matchup":
            norm = _normalize_matchup(body)
            _atomic_write_json(CUSTOM_MATCHUP_PATH, norm)
            self._send_json(200, {"ok": True, "matchup": norm})
            return
        if path == "/api/teams":
            action = str(body.get("action", "save"))
            existing: list[dict] = []
            if STUDIO_TEAMS_PATH.exists():
                try:
                    loaded = json.loads(STUDIO_TEAMS_PATH.read_text(encoding="utf-8"))
                    if isinstance(loaded, list):
                        existing = [x for x in loaded if isinstance(x, dict)]
                except Exception:
                    existing = []

            if action == "delete":
                tid = str(body.get("id", ""))
                existing = [x for x in existing if x.get("id") != tid]
                _atomic_write_json(STUDIO_TEAMS_PATH, existing)
                self._send_json(200, {"ok": True, "presets": _load_saved_presets()})
                return

            name = str(body.get("name", "")).strip() or f"自定义阵容 {len(existing) + 1}"
            team_raw = body.get("team") or []
            norm_team = _normalize_matchup({"p1_team": team_raw}).get("p1_team", [])
            if not norm_team:
                self._send_json(400, {"ok": False, "message": "阵容不能为空"})
                return
            magic = "进化之力" if str(body.get("magic", "")).strip() == "进化之力" else "愿力强化"
            preset = {
                "id": f"custom_{int(time.time() * 1000)}",
                "name": name,
                "magic": magic,
                "team": norm_team,
                "saved_at": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
            }
            existing.insert(0, preset)
            _atomic_write_json(STUDIO_TEAMS_PATH, existing[:40])
            self._send_json(200, {"ok": True, "preset": preset, "presets": _load_saved_presets()})
            return
        if path == "/api/experience":
            action = str(body.get("action", "")).strip()
            if action == "clear":
                with _EXP_LOCK:
                    for p in (EXP_BUFFER_PATH, EXP_META_PATH):
                        if p.exists():
                            p.unlink()
                self._send_json(200, {"ok": True, "exp_stats": _get_exp_stats()})
                return
            if action == "distill":
                if not ARENA_EXE.exists():
                    self._send_json(500, {"ok": False, "message": f"未找到 {ARENA_EXE}"})
                    return
                games = max(1, min(12, int(body.get("games", 6))))
                seed = int(body.get("seed", int(time.time() * 1000) & 0x7FFFFFFF))
                tmp_exp = ROOT / "data" / "models" / f".tmp_distill_{os.getpid()}_{threading.get_ident()}.jsonl"
                t0 = time.perf_counter()
                try:
                    res = subprocess.run(
                        [
                            str(ARENA_EXE),
                            "--games", str(games),
                            "--mode", "random",
                            "--p1", "mcts",
                            "--p2", "heuristic",
                            "--seed", str(seed),
                            "--record-exp", str(tmp_exp),
                            "--record-source", "mcts_distill",
                        ],
                        cwd=str(ROOT),
                        env=_arena_env(),
                        capture_output=True,
                        text=True,
                        encoding="utf-8",
                        errors="replace",
                    )
                    if res.returncode != 0:
                        self._send_json(500, {"ok": False, "message": res.stderr[:400] or res.stdout[:400]})
                        return
                    added, win_added = _append_exp_jsonl(tmp_exp)
                    _record_match_meta({
                        "time": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
                        "source": "MCTS 专家蒸馏",
                        "matchup": f"ISMctsAgent vs HeuristicAgent (random, {games} 局)",
                        "winner": "批量录制",
                        "turns": 0,
                        "games": games,
                        "steps_added": added,
                        "winner_steps": win_added,
                    })
                    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 1)
                    self._send_json(
                        200,
                        {
                            "ok": True,
                            "games": games,
                            "added_steps": added,
                            "elapsed_ms": elapsed_ms,
                            "exp_stats": _get_exp_stats(),
                        },
                    )
                finally:
                    if tmp_exp.exists():
                        try:
                            tmp_exp.unlink()
                        except Exception:
                            pass
                return
            self._send_json(400, {"ok": False, "message": f"Unknown experience action: {action}"})
            return
        if path == "/api/battle":
            if not ARENA_EXE.exists():
                self._send_json(500, {"ok": False, "message": f"未找到 {ARENA_EXE}，请先构建 roco-sim"})
                return
            p1_agent = str(body.get("p1_agent", "neural")).strip()
            p2_agent = str(body.get("p2_agent", "heuristic")).strip()
            valid_agents = {"neural", "neural_mcts", "mcts", "search", "heuristic", "random"}
            if p1_agent not in valid_agents:
                p1_agent = "neural"
            if p2_agent not in valid_agents:
                p2_agent = "heuristic"
            mode = str(body.get("mode", "random")).strip()
            if mode not in {"random", "custom", "custom_mixed", "meta", "mirror"}:
                mode = "random"
            seed = int(body.get("seed", int(time.time() * 1000) & 0x7FFFFFFF))
            save_exp = bool(body.get("save_exp", True))
            matchup = _normalize_matchup(body.get("matchup"))

            tmp_matchup = ROOT / "data" / "models" / f".tmp_battle_{os.getpid()}_{threading.get_ident()}.json"
            tmp_exp = ROOT / "data" / "models" / f".tmp_exp_{os.getpid()}_{threading.get_ident()}.jsonl"
            t0 = time.perf_counter()
            try:
                cmd = [
                    str(ARENA_EXE),
                    "--games", "1",
                    "--mode", mode,
                    "--p1", p1_agent,
                    "--p2", p2_agent,
                    "--seed", str(seed),
                    "--trace",
                ]
                if mode in ("custom", "custom_mixed"):
                    _atomic_write_json(tmp_matchup, matchup)
                    cmd.extend(["--matchup", str(tmp_matchup)])
                if save_exp:
                    cmd.extend(["--record-exp", str(tmp_exp), "--record-source", "studio_battle"])

                res = subprocess.run(
                    cmd,
                    cwd=str(ROOT),
                    env=_arena_env(),
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                )
                if res.returncode != 0:
                    self._send_json(500, {"ok": False, "message": res.stderr[:400] or res.stdout[:400]})
                    return
                trace = parse_trace(res.stdout, f"{p1_agent} vs {p2_agent} ({mode})", mode)
                exp_saved_steps = 0
                if save_exp:
                    exp_saved_steps, win_added = _append_exp_jsonl(tmp_exp)
                    _record_match_meta({
                        "time": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
                        "source": "单局对决录制",
                        "matchup": f"{trace['p1_name']} vs {trace['p2_name']} ({mode})",
                        "winner": trace["winner"],
                        "turns": trace["total_turns"],
                        "games": 1,
                        "steps_added": exp_saved_steps,
                        "winner_steps": win_added,
                    })
                elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 1)
                self._send_json(
                    200,
                    {
                        "ok": True,
                        "trace": trace,
                        "elapsed_ms": elapsed_ms,
                        "exp_saved_steps": exp_saved_steps,
                        "exp_stats": _get_exp_stats(),
                    },
                )
            finally:
                for p in (tmp_matchup, tmp_exp):
                    if p.exists():
                        try:
                            p.unlink()
                        except Exception:
                            pass
            return

        self._send_json(404, {"error": "Not found"})

    def log_message(self, format: str, *args: object) -> None:
        pass


def main() -> None:
    port = 8765
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"Better Roco PVP RL Studio Server listening on http://127.0.0.1:{port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()

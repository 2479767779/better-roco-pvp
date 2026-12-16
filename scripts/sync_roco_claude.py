"""Sync real base stats, abilities, skills, and learnsets from MIT roco-claude into data/roco_world.db.

Usage:
  python scripts/sync_roco_claude.py
  python scripts/sync_roco_claude.py --local-dir path/to/raw
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import re
import sqlite3
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DB = ROOT / "data" / "roco_world.db"
DEFAULT_TYPE_CHART = ROOT / "data" / "type_chart.json"
DEFAULT_SUMMARY = ROOT / "data" / "models" / "db_sync_summary.json"
POKEMON_URL = "https://zyx20180209.github.io/roco-claude/data/raw/pokemon.json"
SKILLS_URL = "https://zyx20180209.github.io/roco-claude/data/raw/skills.json"
SHOWDOWN_PAGE_URL = "https://roco-showdown.com/rocoshowdown"
SHOWDOWN_FALLBACK_URL = "https://roco-showdown.com/rocoshowdown/data/pet-runtime-72a3173818f2.json"

TYPE_ALIASES = {
    "地面": "地",
    "土": "地",
    "幽灵": "幽",
    "恶魔": "恶",
    "格斗": "武",
    "飞行": "翼",
    "超能": "萌",
    "机械系": "机械",
    "普通系": "普通",
}

CATEGORY_MAP = {
    "物攻": "物理",
    "物理": "物理",
    "物理攻击": "物理",
    "魔攻": "魔法",
    "魔法": "魔法",
    "魔法攻击": "魔法",
    "防御": "防御",
    "状态": "状态",
    "变化": "状态",
    "辅助": "状态",
}


def norm_name(s: str) -> str:
    return re.sub(r"[（()）\s·•\-_]", "", (s or "").strip())


def base_form_name(s: str) -> str:
    return re.split(r"[（(]", (s or "").strip(), maxsplit=1)[0].strip()


def normalize_type(raw: str, valid_types: set[str]) -> str:
    s = (raw or "").strip()
    if s in valid_types:
        return s
    if s in TYPE_ALIASES:
        return TYPE_ALIASES[s]
    if s.endswith("系") and s[:-1] in valid_types:
        return s[:-1]
    return s or "普通"


def normalize_category(raw: str) -> str:
    return CATEGORY_MAP.get((raw or "").strip(), "状态")


def parse_stat(val: object, fallback: int) -> int:
    try:
        v = int(str(val).strip())
        return v if v > 0 else fallback
    except (ValueError, TypeError):
        return fallback


def parse_opt_int(val: object) -> int | None:
    if val is None:
        return None
    s = str(val).strip()
    if not s or s in ("—", "-", "--"):
        return None
    m = re.search(r"-?\d+", s)
    return int(m.group(0)) if m else None


def parse_ability(raw: str) -> tuple[str, str] | None:
    s = (raw or "").strip()
    if not s or s in (":", "："):
        return None
    if "：" in s:
        name, desc = s.split("：", 1)
    elif ":" in s:
        name, desc = s.split(":", 1)
    else:
        name, desc = s, ""
    name = name.strip()
    desc = desc.strip()
    return (name, desc) if name else None


def fetch_json_with_retry(url: str, max_retries: int = 4) -> object | None:
    delays = [2.0, 3.0, 5.0, 6.0]
    for attempt in range(max_retries):
        try:
            req = urllib.request.Request(
                url,
                headers={
                    "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
                    "Accept": "application/json",
                },
            )
            with urllib.request.urlopen(req, timeout=25) as resp:
                return json.loads(resp.read().decode("utf-8"))
        except Exception as exc:
            print(f"Fetch attempt {attempt + 1}/{max_retries} failed for {url}: {exc}")
            if attempt + 1 < max_retries:
                time.sleep(delays[attempt])
    return None


def fetch_text_with_retry(url: str, max_retries: int = 3) -> str | None:
    delays = [1.5, 3.0, 5.0]
    for attempt in range(max_retries):
        try:
            req = urllib.request.Request(
                url,
                headers={"User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"},
            )
            with urllib.request.urlopen(req, timeout=20) as resp:
                return resp.read().decode("utf-8", errors="ignore")
        except Exception as exc:
            print(f"Fetch text attempt {attempt + 1}/{max_retries} failed for {url}: {exc}")
            if attempt + 1 < max_retries:
                time.sleep(delays[attempt])
    return None


def sync_roco_showdown_placeholders(conn: sqlite3.Connection) -> dict:
    """Enrich placeholder pets in DB using verified Roco Showdown runtime stats."""
    cur = conn.cursor()
    runtime_url = SHOWDOWN_FALLBACK_URL
    html = fetch_text_with_retry(SHOWDOWN_PAGE_URL)
    if html:
        m = re.search(r"/rocoshowdown/data/pet-runtime-[^\"'\\\s]+\.json", html)
        if m:
            runtime_url = "https://roco-showdown.com" + m.group(0)

    data = fetch_json_with_retry(runtime_url)
    if not isinstance(data, dict):
        return {
            "showdown_url": runtime_url,
            "showdown_pets_updated": 0,
            "error": "unreachable",
        }

    by_name: dict[str, dict] = {}
    for v in data.values():
        if isinstance(v, dict) and v.get("name"):
            by_name[str(v["name"]).strip()] = v

    placeholders = cur.execute(
        "SELECT name, notes FROM pets WHERE hp=105 AND atk=95 AND matk=95 AND def=85 AND mdef=85 AND spd=95"
    ).fetchall()

    updated = 0
    for name, notes in placeholders:
        hit = by_name.get(name) or by_name.get(base_form_name(name))
        if not hit:
            continue
        try:
            vals = [
                int(hit["hp_max_race"]),
                int(hit["phy_attack_race"]),
                int(hit["spe_attack_race"]),
                int(hit["phy_defence_race"]),
                int(hit["spe_defence_race"]),
                int(hit["speed_race"]),
            ]
        except (KeyError, TypeError, ValueError):
            continue
        if not all(v > 0 for v in vals):
            continue

        new_notes = notes or ""
        if "种族值采用标准PVP基准估算" in new_notes:
            new_notes = new_notes.replace("种族值采用标准PVP基准估算", "种族值同步自 Roco Showdown")
        elif "Roco Showdown" not in new_notes:
            new_notes = (new_notes + " · 种族值同步自 Roco Showdown").strip(" ·")

        cur.execute(
            """
            UPDATE pets
            SET hp = ?, atk = ?, matk = ?, def = ?, mdef = ?, spd = ?, notes = ?
            WHERE name = ?
            """,
            (*vals, new_notes, name),
        )
        updated += cur.rowcount

    conn.commit()
    total_pets = cur.execute("SELECT COUNT(*) FROM pets").fetchone()[0]
    placeholder_after = cur.execute(
        "SELECT COUNT(*) FROM pets WHERE hp=105 AND atk=95 AND matk=95 AND def=85 AND mdef=85 AND spd=95"
    ).fetchone()[0]
    return {
        "showdown_url": runtime_url,
        "showdown_pets_updated": updated,
        "real_stat_pets_after": total_pets - placeholder_after,
    }


def write_summary(cur: sqlite3.Cursor, summary_path: Path, extra: dict | None = None) -> dict:
    total_pets = cur.execute("SELECT COUNT(*) FROM pets").fetchone()[0]
    placeholder_pets = cur.execute(
        "SELECT COUNT(*) FROM pets WHERE hp=105 AND atk=95 AND matk=95 AND def=85 AND mdef=85 AND spd=95"
    ).fetchone()[0]
    real_stats_pets = total_pets - placeholder_pets
    total_skills = cur.execute("SELECT COUNT(*) FROM skills").fetchone()[0]
    total_learnsets = cur.execute("SELECT COUNT(*) FROM pet_skills").fetchone()[0]
    learnset_pets = cur.execute("SELECT COUNT(DISTINCT pet_name) FROM pet_skills").fetchone()[0]
    total_abilities = cur.execute("SELECT COUNT(*) FROM abilities").fetchone()[0]
    by_source = dict(cur.execute("SELECT source, COUNT(*) FROM pets GROUP BY source").fetchall())
    skills_by_source = dict(cur.execute("SELECT source, COUNT(*) FROM skills GROUP BY source").fetchall())

    summary = {
        "total_pets": total_pets,
        "real_stats_pets": real_stats_pets,
        "placeholder_pets": placeholder_pets,
        "total_skills": total_skills,
        "total_learnsets": total_learnsets,
        "learnset_pets": learnset_pets,
        "total_abilities": total_abilities,
        "by_source": by_source,
        "skills_by_source": skills_by_source,
        "synced_at": dt.datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
    }
    if extra:
        summary.update(extra)
    summary_path.parent.mkdir(parents=True, exist_ok=True)
    summary_path.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    return summary


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync roco-claude pokemon.json & skills.json into roco_world.db")
    parser.add_argument("--db", default=str(DEFAULT_DB), help="Path to roco_world.db")
    parser.add_argument("--local-dir", help="Optional local folder with pokemon.json and skills.json")
    parser.add_argument("--summary-out", default=str(DEFAULT_SUMMARY), help="Output summary JSON path")
    parser.add_argument("--showdown-only", action="store_true", help="Only sync placeholder stats from roco-showdown.com")
    parser.add_argument("--skip-showdown", action="store_true", help="Skip roco-showdown.com placeholder sync")
    args = parser.parse_args()

    db_path = Path(args.db)
    if not db_path.exists():
        print(f"ERROR: Database not found: {db_path}")
        return 1

    if args.showdown_only:
        conn = sqlite3.connect(str(db_path))
        cur = conn.cursor()
        sd_info = sync_roco_showdown_placeholders(conn)
        summary = write_summary(cur, Path(args.summary_out), {"showdown_pets_updated": sd_info.get("showdown_pets_updated", 0)})
        conn.close()
        print("Synced roco-showdown:", json.dumps(sd_info, ensure_ascii=False))
        print("DB Summary:", json.dumps(summary, ensure_ascii=False))
        return 0

    valid_types: set[str] = set()
    if DEFAULT_TYPE_CHART.exists():
        tc = json.loads(DEFAULT_TYPE_CHART.read_text(encoding="utf-8"))
        valid_types = set(tc.get("types") or [])

    if args.local_dir:
        ld = Path(args.local_dir)
        p_file = ld / "pokemon.json"
        s_file = ld / "skills.json"
        pokemon_list = json.loads(p_file.read_text(encoding="utf-8")) if p_file.exists() else None
        skills_list = json.loads(s_file.read_text(encoding="utf-8")) if s_file.exists() else None
    else:
        pokemon_list = fetch_json_with_retry(POKEMON_URL)
        skills_list = fetch_json_with_retry(SKILLS_URL)

    conn = sqlite3.connect(str(db_path))
    cur = conn.cursor()

    if pokemon_list is None and skills_list is None:
        print("WARNING: Remote sources unreachable; writing local DB summary without changes.")
        summary = write_summary(cur, Path(args.summary_out))
        conn.close()
        print("DB Summary:", json.dumps(summary, ensure_ascii=False))
        return 0

    # Build lookup maps from roco-claude pokemon.json
    by_exact: dict[str, dict] = {}
    by_norm: dict[str, dict] = {}
    by_base_norm: dict[str, dict] = {}
    for entry in (pokemon_list or []):
        dname = (entry.get("display_name") or "").strip()
        bname = (entry.get("base_name") or "").strip()
        fname = (entry.get("form_name") or "").strip()
        for cand in (dname, f"{bname}{fname}".strip(), bname):
            if not cand:
                continue
            by_exact.setdefault(cand, entry)
            by_norm.setdefault(norm_name(cand), entry)
        if bname:
            by_base_norm.setdefault(norm_name(bname), entry)

    # 1. Insert missing skills from skills.json
    added_skills = 0
    for sk in (skills_list or []):
        sname = (sk.get("name") or "").strip()
        if not sname:
            continue
        t_norm = normalize_type(sk.get("attribute") or "普通", valid_types)
        cat_norm = normalize_category(sk.get("category") or "状态")
        cost_val = parse_opt_int(sk.get("energy_consumption"))
        cost = cost_val if cost_val is not None else 0
        pwr = parse_opt_int(sk.get("power"))
        if pwr is not None and pwr <= 0:
            pwr = None
        desc = (sk.get("description") or "").strip()
        sid = f"rc_sk_{sk.get('id') or sname}"
        cur.execute(
            """
            INSERT OR IGNORE INTO skills
              (id, name, aliases_json, skill_type, category, cost, power, priority, hits, tags_json, effect_summary, source)
            VALUES (?, ?, '[]', ?, ?, ?, ?, 0, 1, '[]', ?, 'roco_claude')
            """,
            (sid, sname, t_norm, cat_norm, cost, pwr, desc),
        )
        added_skills += cur.rowcount

    known_skills = {r[0] for r in cur.execute("SELECT name FROM skills").fetchall()}

    # 2. Enrich bwiki_s5 placeholder pets with real stats & abilities
    bwiki_rows = cur.execute(
        "SELECT name, hp, atk, matk, def, mdef, spd, traits_json, notes FROM pets WHERE source = 'bwiki_s5'"
    ).fetchall()

    updated_pets = 0
    for name, hp, atk, matk, df, mdef, spd, traits_json, notes in bwiki_rows:
        matched = (
            by_exact.get(name)
            or by_norm.get(norm_name(name))
            or by_base_norm.get(norm_name(base_form_name(name)))
        )
        if not matched:
            continue

        st = matched.get("stats") or {}
        new_hp = parse_stat(st.get("hp"), hp)
        new_atk = parse_stat(st.get("attack"), atk)
        new_matk = parse_stat(st.get("special_attack"), matk)
        new_def = parse_stat(st.get("defense"), df)
        new_mdef = parse_stat(st.get("special_defense"), mdef)
        new_spd = parse_stat(st.get("speed"), spd)

        existing_traits = json.loads(traits_json) if traits_json else []
        ab = parse_ability(matched.get("ability") or "")
        if ab:
            ab_name, ab_desc = ab
            ab_label = f"{ab_name}({ab_desc})" if ab_desc else ab_name
            if not any(ab_name in t for t in existing_traits):
                existing_traits.append(ab_label)
            cur.execute(
                "INSERT OR IGNORE INTO abilities (name, description) VALUES (?, ?)",
                (ab_name, ab_desc or ab_name),
            )

        new_notes = notes or ""
        if "种族值采用标准PVP基准估算" in new_notes:
            new_notes = new_notes.replace(
                "种族值采用标准PVP基准估算",
                "已同步 roco-claude 实测种族值",
            )

        cur.execute(
            """
            UPDATE pets
            SET hp = ?, atk = ?, matk = ?, def = ?, mdef = ?, spd = ?, traits_json = ?, notes = ?, source = 'bwiki_s5+roco_claude'
            WHERE name = ? AND source = 'bwiki_s5'
            """,
            (
                new_hp,
                new_atk,
                new_matk,
                new_def,
                new_mdef,
                new_spd,
                json.dumps(existing_traits, ensure_ascii=False),
                new_notes,
                name,
            ),
        )
        updated_pets += 1

    # 3. Enrich pet_skills learnsets from both pokemon.json and skills.json
    all_db_pets = cur.execute("SELECT name FROM pets").fetchall()
    db_by_norm: dict[str, list[str]] = {}
    for (pname,) in all_db_pets:
        db_by_norm.setdefault(norm_name(pname), []).append(pname)

    added_links = 0
    for (pname,) in all_db_pets:
        matched = (
            by_exact.get(pname)
            or by_norm.get(norm_name(pname))
            or by_base_norm.get(norm_name(base_form_name(pname)))
        )
        if not matched:
            continue
        sk_obj = matched.get("skills") or {}
        pool = []
        for bucket in ("moves", "jinengshi", "xuemai"):
            pool.extend(sk_obj.get(bucket) or [])
        for sname in pool:
            if sname in known_skills:
                cur.execute(
                    "INSERT OR IGNORE INTO pet_skills (pet_name, skill_name, learn_source) VALUES (?, ?, ?)",
                    (pname, sname, "roco_claude"),
                )
                added_links += cur.rowcount

    for sk in (skills_list or []):
        sname = (sk.get("name") or "").strip()
        if sname not in known_skills:
            continue
        for learner in (sk.get("learners") or []):
            lname = (learner.get("name") or "").strip()
            if not lname:
                continue
            targets = db_by_norm.get(norm_name(lname)) or db_by_norm.get(
                norm_name(base_form_name(lname)), []
            )
            for pname in targets:
                cur.execute(
                    "INSERT OR IGNORE INTO pet_skills (pet_name, skill_name, learn_source) VALUES (?, ?, ?)",
                    (pname, sname, "roco_claude"),
                )
                added_links += cur.rowcount

    conn.commit()
    sd_info = {}
    if not args.skip_showdown:
        sd_info = sync_roco_showdown_placeholders(conn)
    summary = write_summary(
        cur,
        Path(args.summary_out),
        {"showdown_pets_updated": sd_info.get("showdown_pets_updated", 0)} if sd_info else None,
    )
    conn.close()

    print(
        f"Synced roco-claude: updated {updated_pets} bwiki_s5 pets, "
        f"added {added_skills} skills, added {added_links} learnset links."
    )
    print("DB Summary:", json.dumps(summary, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

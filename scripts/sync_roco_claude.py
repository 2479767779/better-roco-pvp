"""Sync real base stats, abilities, and learnsets from MIT roco-claude into data/roco_world.db.

Usage:
  python scripts/sync_roco_claude.py
  python scripts/sync_roco_claude.py --local-json path/to/pokemon.json
"""

from __future__ import annotations

import argparse
import json
import sqlite3
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DB = ROOT / "data" / "roco_world.db"
REMOTE_URL = "https://zyx20180209.github.io/roco-claude/data/raw/pokemon.json"


def parse_stat(val: object, fallback: int) -> int:
    try:
        v = int(str(val).strip())
        return v if v > 0 else fallback
    except (ValueError, TypeError):
        return fallback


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


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync roco-claude pokemon.json into roco_world.db")
    parser.add_argument("--db", default=str(DEFAULT_DB), help="Path to roco_world.db")
    parser.add_argument("--local-json", help="Optional local pokemon.json path instead of fetching URL")
    args = parser.parse_args()

    db_path = Path(args.db)
    if not db_path.exists():
        print(f"ERROR: Database not found: {db_path}")
        return 1

    if args.local_json:
        p = Path(args.local_json)
        if not p.exists():
            print(f"ERROR: Local JSON not found: {p}")
            return 1
        pokemon_list = json.loads(p.read_text(encoding="utf-8"))
    else:
        try:
            req = urllib.request.Request(REMOTE_URL, headers={"User-Agent": "Mozilla/5.0"})
            with urllib.request.urlopen(req, timeout=20) as resp:
                pokemon_list = json.loads(resp.read().decode("utf-8"))
        except Exception as exc:
            print(f"WARNING: Could not fetch {REMOTE_URL}: {exc}")
            print("Leaving existing data/roco_world.db untouched.")
            return 0

    by_name: dict[str, dict] = {}
    for entry in pokemon_list:
        for key in (entry.get("display_name"), entry.get("base_name")):
            if key:
                k = str(key).strip()
                if k and k not in by_name:
                    by_name[k] = entry

    conn = sqlite3.connect(str(db_path))
    cur = conn.cursor()

    known_skills = {r[0] for r in cur.execute("SELECT name FROM skills").fetchall()}
    bwiki_rows = cur.execute(
        "SELECT name, hp, atk, matk, def, mdef, spd, traits_json, notes FROM pets WHERE source = 'bwiki_s5'"
    ).fetchall()

    updated_pets = 0
    for name, hp, atk, matk, df, mdef, spd, traits_json, notes in bwiki_rows:
        matched = by_name.get(name)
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

    # Also enrich missing pet_skills learnsets non-destructively (INSERT OR IGNORE)
    all_db_pets = {r[0] for r in cur.execute("SELECT name FROM pets").fetchall()}
    added_links = 0
    for pname in all_db_pets:
        matched = by_name.get(pname)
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

    conn.commit()
    conn.close()
    print(f"Synced roco-claude: updated {updated_pets} bwiki_s5 pets, added {added_links} learnset links.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

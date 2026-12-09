"""Build normalized data/roco_world.db from MIT NRC_AI + S5 BWIKI exports + curated JSON overlays."""

from __future__ import annotations

import argparse
import json
import re
import sqlite3
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA_DIR = ROOT / "data"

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

BUILTIN_MARKS = [
    ("中毒印记", "负面印记（全队共享，换人不消失）：持续触发中毒或配合毒系技能减费/增伤。"),
    ("湿润印记", "正面印记：水系联动印记。"),
    ("龙噬印记", "正面印记：释放基础能耗等于5的技能时攻击+40%。"),
    ("风起印记", "正面印记：先手攻击时技能威力+20%。"),
    ("蓄电印记", "正面印记：入场首回合技能威力+10。"),
    ("光合印记", "正面印记：回合结束额外回复1点能量。"),
    ("攻击印记", "正面印记：技能威力提升10%。"),
    ("减速印记", "负面印记：降低目标速度10%。"),
    ("迟缓印记", "正面印记：后手攻击时技能威力+30%。"),
    ("降灵印记", "负面印记：换上场时失去1点能量。"),
    ("星陨印记", "负面印记：造成伤害时消耗或引爆，x层引爆固伤公式约为 x²+24x-24。"),
    ("荆刺印记", "负面印记：敌方精灵入场时失去6%生命值。"),
    ("蓄势印记", "正面印记：攻击技能威力+30%且能耗+1（可叠加）。"),
]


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
    s = (raw or "").strip()
    return CATEGORY_MAP.get(s, "状态")


def base_pet_group_name(name: str) -> str:
    """Strip parenthetical form suffix e.g. '鸭吉吉（蓬松的样子）' -> '鸭吉吉'."""
    return re.split(r"[（(]", name, maxsplit=1)[0].strip()


def parse_bwiki_int(val: object) -> int | None:
    if val is None:
        return None
    s = str(val).strip()
    if not s or s in ("—", "-", "--"):
        return None
    m = re.search(r"-?\d+", s)
    return int(m.group(0)) if m else None


def main() -> int:
    parser = argparse.ArgumentParser(description="Build data/roco_world.db")
    parser.add_argument("--nrc-db", help="Optional path to NRC_AI data/nrc.db")
    parser.add_argument("--out", default=str(DATA_DIR / "roco_world.db"), help="Output SQLite DB path")
    args = parser.parse_args()

    type_chart = json.loads((DATA_DIR / "type_chart.json").read_text(encoding="utf-8"))
    valid_types = set(type_chart["types"])

    curated_pets = json.loads((DATA_DIR / "pets.json").read_text(encoding="utf-8"))
    curated_skills = json.loads((DATA_DIR / "skills.json").read_text(encoding="utf-8"))
    curated_meta = json.loads((DATA_DIR / "meta_sets.json").read_text(encoding="utf-8"))

    bwiki_pets_path = DATA_DIR / "bwiki_pets_s5.json"
    bwiki_skills_path = DATA_DIR / "bwiki_skills_s5.json"
    bwiki_pets = json.loads(bwiki_pets_path.read_text(encoding="utf-8")) if bwiki_pets_path.exists() else []
    bwiki_skills = json.loads(bwiki_skills_path.read_text(encoding="utf-8")) if bwiki_skills_path.exists() else []

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if out_path.exists():
        out_path.unlink()

    dst = sqlite3.connect(str(out_path))
    cur = dst.cursor()

    cur.executescript(
        """
        CREATE TABLE pets (
            id TEXT PRIMARY KEY,
            name TEXT UNIQUE NOT NULL,
            aliases_json TEXT NOT NULL,
            types_json TEXT NOT NULL,
            hp INTEGER NOT NULL,
            atk INTEGER NOT NULL,
            matk INTEGER NOT NULL,
            def INTEGER NOT NULL,
            mdef INTEGER NOT NULL,
            spd INTEGER NOT NULL,
            traits_json TEXT NOT NULL,
            evo_chain TEXT NOT NULL,
            notes TEXT NOT NULL,
            source TEXT NOT NULL
        );

        CREATE TABLE skills (
            id TEXT PRIMARY KEY,
            name TEXT UNIQUE NOT NULL,
            aliases_json TEXT NOT NULL,
            skill_type TEXT NOT NULL,
            category TEXT NOT NULL,
            cost INTEGER NOT NULL,
            power INTEGER,
            priority INTEGER NOT NULL,
            hits INTEGER NOT NULL,
            tags_json TEXT NOT NULL,
            effect_summary TEXT NOT NULL,
            source TEXT NOT NULL
        );

        CREATE TABLE pet_skills (
            pet_name TEXT NOT NULL,
            skill_name TEXT NOT NULL,
            learn_source TEXT NOT NULL,
            PRIMARY KEY (pet_name, skill_name)
        );

        CREATE TABLE abilities (
            name TEXT PRIMARY KEY,
            description TEXT NOT NULL
        );

        CREATE TABLE marks (
            name TEXT PRIMARY KEY,
            description TEXT NOT NULL
        );

        CREATE TABLE meta_sets (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pet_name TEXT NOT NULL,
            set_name TEXT NOT NULL,
            popularity REAL NOT NULL,
            nature TEXT NOT NULL,
            ivs_json TEXT NOT NULL,
            skills_json TEXT NOT NULL,
            playstyle TEXT NOT NULL,
            threat_note TEXT NOT NULL
        );
        """
    )

    abilities_map: dict[str, str] = {}
    unexpected_types: set[str] = set()

    # Layer 1: Optional NRC_AI nrc.db (stats, traits, 20k learnsets, evolution chains)
    if args.nrc_db and Path(args.nrc_db).exists():
        src = sqlite3.connect(args.nrc_db)
        src_cur = src.cursor()

        evo_by_pet: dict[str, str] = {}
        for from_name, to_name, chain_text in src_cur.execute("SELECT from_name, to_name, chain_text FROM evolution"):
            if chain_text:
                if from_name:
                    evo_by_pet.setdefault(from_name, chain_text)
                if to_name:
                    evo_by_pet.setdefault(to_name, chain_text)

        nrc_id_to_name: dict[int, str] = {}
        for row in src_cur.execute(
            "SELECT id, name, element, evo_stage, ability, base_hp, base_atk, base_spatk, base_def, base_spdef, base_speed, spirit_no FROM pokemon"
        ):
            pid, name, elem, evo_stage, ability, hp, atk, matk, df, mdef, spd, spirit_no = row
            nrc_id_to_name[pid] = name
            t_norm = normalize_type(elem, valid_types)
            if t_norm not in valid_types:
                unexpected_types.add(t_norm)
            traits = []
            if ability and ability.strip() not in ("", ":"):
                ab_str = ability.strip()
                if ":" in ab_str:
                    ab_name, ab_desc = ab_str.split(":", 1)
                elif "：" in ab_str:
                    ab_name, ab_desc = ab_str.split("：", 1)
                else:
                    ab_name, ab_desc = ab_str, ""
                ab_name, ab_desc = ab_name.strip(), ab_desc.strip()
                if ab_name:
                    traits.append(ab_name)
                    abilities_map.setdefault(ab_name, ab_desc or ab_str)

            evo_chain = evo_by_pet.get(name, evo_stage or "")
            notes = f"{spirit_no} {evo_stage}".strip() if spirit_no or evo_stage else ""
            cur.execute(
                """
                INSERT OR REPLACE INTO pets (id, name, aliases_json, types_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes, source)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    f"nrc_{pid}",
                    name,
                    json.dumps([], ensure_ascii=False),
                    json.dumps([t_norm], ensure_ascii=False),
                    int(hp or 80),
                    int(atk or 80),
                    int(matk or 80),
                    int(df or 80),
                    int(mdef or 80),
                    int(spd or 80),
                    json.dumps(traits, ensure_ascii=False),
                    evo_chain,
                    notes,
                    "nrc_ai",
                ),
            )

        nrc_sid_to_name: dict[int, str] = {}
        for row in src_cur.execute("SELECT id, name, element, category, energy_cost, power, description FROM skill"):
            sid, name, elem, cat, cost, power, desc = row
            nrc_sid_to_name[sid] = name
            t_norm = normalize_type(elem, valid_types)
            if t_norm not in valid_types:
                unexpected_types.add(t_norm)
            cat_norm = normalize_category(cat)
            pwr_val = int(power) if (power is not None and int(power) > 0) else None
            cur.execute(
                """
                INSERT OR REPLACE INTO skills (id, name, aliases_json, skill_type, category, cost, power, priority, hits, tags_json, effect_summary, source)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    f"nrc_sk_{sid}",
                    name,
                    json.dumps([], ensure_ascii=False),
                    t_norm,
                    cat_norm,
                    int(cost or 0),
                    pwr_val,
                    0,
                    1,
                    json.dumps([], ensure_ascii=False),
                    (desc or "").strip(),
                    "nrc_ai",
                ),
            )

        learn_pairs: set[tuple[str, str]] = set()
        for pid, sid in src_cur.execute("SELECT pokemon_id, skill_id FROM pokemon_skill"):
            pname = nrc_id_to_name.get(pid)
            sname = nrc_sid_to_name.get(sid)
            if pname and sname:
                learn_pairs.add((pname, sname))
                base = base_pet_group_name(pname)
                if base and base != pname:
                    learn_pairs.add((base, sname))

        cur.executemany(
            "INSERT OR IGNORE INTO pet_skills (pet_name, skill_name, learn_source) VALUES (?, ?, ?)",
            [(p, s, "nrc_ai") for p, s in learn_pairs],
        )
        src.close()

    # Layer 2: S5 BWIKI Pets (674 forms) & Skills (608 skills)
    existing_pets = {
        r[0]: r
        for r in cur.execute(
            "SELECT name, id, aliases_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes FROM pets"
        ).fetchall()
    }
    for bp in bwiki_pets:
        name = (bp.get("name") or "").strip()
        if not name:
            continue
        raw_types = bp.get("types") or ["普通"]
        norm_types = [normalize_type(t, valid_types) for t in raw_types]
        for t in norm_types:
            if t not in valid_types:
                unexpected_types.add(t)
        season = (bp.get("season") or "").strip()
        num = (bp.get("number") or "").strip()

        # Match exact name or parenthetical base form in existing NRC data
        matched_row = existing_pets.get(name)
        if matched_row is None:
            # e.g., BWIKI has '鸭吉吉', NRC has '鸭吉吉（蓬松的样子）'
            for ename, erow in existing_pets.items():
                if base_pet_group_name(ename) == name:
                    matched_row = erow
                    break

        if matched_row:
            _, old_id, aliases_json, hp, atk, matk, df, mdef, spd, traits_json, evo_chain, old_notes = matched_row
            note_parts = [p for p in [f"NO.{num}" if num else "", season, old_notes] if p]
            notes = " · ".join(dict.fromkeys(note_parts))
            # Prefer exact BWIKI name as a row (keeping NRC variant rows if distinct)
            cur.execute(
                """
                INSERT OR REPLACE INTO pets (id, name, aliases_json, types_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes, source)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    bp.get("id") or old_id,
                    name,
                    aliases_json,
                    json.dumps(norm_types, ensure_ascii=False),
                    hp,
                    atk,
                    matk,
                    df,
                    mdef,
                    spd,
                    traits_json,
                    evo_chain,
                    notes,
                    "bwiki_s5+nrc",
                ),
            )
            # Also update dual types on NRC variant rows sharing the same base name
            for ename, erow in existing_pets.items():
                if ename != name and base_pet_group_name(ename) == name:
                    cur.execute(
                        "UPDATE pets SET types_json = ? WHERE name = ?",
                        (json.dumps(norm_types, ensure_ascii=False), ename),
                    )
        else:
            notes = f"NO.{num} · {season}图鉴已收录（种族值采用标准PVP基准估算）".strip(" ·")
            cur.execute(
                """
                INSERT OR REPLACE INTO pets (id, name, aliases_json, types_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes, source)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    bp.get("id") or f"bw_{num}_{name}",
                    name,
                    json.dumps([], ensure_ascii=False),
                    json.dumps(norm_types, ensure_ascii=False),
                    105,
                    95,
                    95,
                    85,
                    85,
                    95,
                    json.dumps([], ensure_ascii=False),
                    "",
                    notes,
                    "bwiki_s5",
                ),
            )

    # Add safe base-name aliases for variant-only pets (e.g., 棋骑士（白子） -> alias 棋骑士)
    all_pet_names = {r[0] for r in cur.execute("SELECT name FROM pets").fetchall()}
    for pname in list(all_pet_names):
        base = base_pet_group_name(pname)
        if base and base != pname and base not in all_pet_names:
            row = cur.execute("SELECT aliases_json FROM pets WHERE name = ?", (pname,)).fetchone()
            if row:
                aliases = json.loads(row[0])
                if base not in aliases:
                    aliases.append(base)
                    cur.execute(
                        "UPDATE pets SET aliases_json = ? WHERE name = ?",
                        (json.dumps(aliases, ensure_ascii=False), pname),
                    )

    # Upsert all 608 S5 BWIKI skills
    for bs in bwiki_skills:
        name = (bs.get("name") or "").strip()
        if not name:
            continue
        t_norm = normalize_type(bs.get("type") or "普通", valid_types)
        if t_norm not in valid_types:
            unexpected_types.add(t_norm)
        cat_norm = normalize_category(bs.get("category") or "状态")
        cost_val = parse_bwiki_int(bs.get("energy"))
        cost = cost_val if cost_val is not None else 0
        power = parse_bwiki_int(bs.get("power"))
        tags = list(bs.get("tags") or [])
        desc = (bs.get("description") or "").strip()

        existing_sk = cur.execute("SELECT aliases_json, id FROM skills WHERE name = ?", (name,)).fetchone()
        aliases = json.loads(existing_sk[0]) if existing_sk else []
        sid = (bs.get("id") or (existing_sk[1] if existing_sk else f"bw_sk_{name}"))

        cur.execute(
            """
            INSERT OR REPLACE INTO skills (id, name, aliases_json, skill_type, category, cost, power, priority, hits, tags_json, effect_summary, source)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                sid,
                name,
                json.dumps(aliases, ensure_ascii=False),
                t_norm,
                cat_norm,
                cost,
                power,
                0,
                1,
                json.dumps(tags, ensure_ascii=False),
                desc,
                "bwiki_s5",
            ),
        )

    # Layer 3: Overlay curated pets.json / skills.json / meta_sets.json
    existing_pet_names = {r[0] for r in cur.execute("SELECT name FROM pets").fetchall()}
    for item in curated_pets:
        name = item["name"]
        aliases = [a for a in item.get("aliases", []) if a not in existing_pet_names or a == name]
        row = cur.execute("SELECT aliases_json, traits_json, evo_chain, id FROM pets WHERE name = ?", (name,)).fetchone()
        if row:
            merged_aliases = list(dict.fromkeys([*json.loads(row[0]), *aliases]))
            merged_traits = list(dict.fromkeys([*item.get("traits", []), *json.loads(row[1])]))
            evo_chain = row[2]
            pid = row[3]
        else:
            merged_aliases = aliases
            merged_traits = item.get("traits", [])
            evo_chain = ""
            pid = item["id"]

        bs = item["base_stats"]
        cur.execute(
            """
            INSERT OR REPLACE INTO pets (id, name, aliases_json, types_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes, source)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                pid,
                name,
                json.dumps(merged_aliases, ensure_ascii=False),
                json.dumps(item["types"], ensure_ascii=False),
                int(bs["hp"]),
                int(bs["atk"]),
                int(bs["matk"]),
                int(bs["def"]),
                int(bs["mdef"]),
                int(bs["spd"]),
                json.dumps(merged_traits, ensure_ascii=False),
                evo_chain,
                item.get("notes", ""),
                "curated",
            ),
        )

    for item in curated_skills:
        name = item["name"]
        row = cur.execute("SELECT aliases_json, id, effect_summary, tags_json FROM skills WHERE name = ?", (name,)).fetchone()
        if row:
            merged_aliases = list(dict.fromkeys([*json.loads(row[0]), *item.get("aliases", [])]))
            merged_tags = list(dict.fromkeys([*item.get("tags", []), *json.loads(row[3])]))
            sid = row[1]
            summary = row[2] or item.get("effect_summary", "")
        else:
            merged_aliases = item.get("aliases", [])
            merged_tags = item.get("tags", [])
            sid = f"curated_{name}"
            summary = item.get("effect_summary", "")

        cur.execute(
            """
            INSERT OR REPLACE INTO skills (id, name, aliases_json, skill_type, category, cost, power, priority, hits, tags_json, effect_summary, source)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            (
                sid,
                name,
                json.dumps(merged_aliases, ensure_ascii=False),
                normalize_type(item["type"], valid_types),
                normalize_category(item["category"]),
                int(item["cost"]),
                int(item["power"]) if item.get("power") is not None else None,
                int(item.get("priority", 0)),
                int(item.get("hits", 1)),
                json.dumps(merged_tags, ensure_ascii=False),
                summary,
                "curated",
            ),
        )

    cur.executemany(
        "INSERT OR REPLACE INTO abilities (name, description) VALUES (?, ?)",
        sorted(abilities_map.items()),
    )
    cur.executemany(
        "INSERT OR REPLACE INTO marks (name, description) VALUES (?, ?)",
        BUILTIN_MARKS,
    )
    for pet_name, sets in curated_meta.items():
        for s in sets:
            cur.execute(
                """
                INSERT INTO meta_sets (pet_name, set_name, popularity, nature, ivs_json, skills_json, playstyle, threat_note)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                """,
                (
                    pet_name,
                    s["set_name"],
                    float(s["popularity"]),
                    s.get("nature", ""),
                    json.dumps(s.get("ivs", {}), ensure_ascii=False),
                    json.dumps(s.get("skills", []), ensure_ascii=False),
                    s.get("playstyle", ""),
                    s.get("threat_note", ""),
                ),
            )

    dst.commit()
    counts = {
        tbl: cur.execute(f"SELECT COUNT(*) FROM {tbl}").fetchone()[0]
        for tbl in ("pets", "skills", "pet_skills", "abilities", "marks", "meta_sets")
    }
    print(f"Built {out_path} ({out_path.stat().st_size / 1024.0:.1f} KB)")
    print("Row counts:", counts)
    print("Unexpected types:", unexpected_types or "None (all 18 valid)")
    for check in ("冥古龙", "画间沉铁兽", "克莱因龙", "乐乐鲨"):
        print("  Pet", check, "->", cur.execute("SELECT name, types_json, source FROM pets WHERE name = ?", (check,)).fetchone())
    for sk in ("羽翼庇护", "吓退", "冥暗诅咒", "严霜"):
        print("  Skill", sk, "->", cur.execute("SELECT name, skill_type, category, cost, power FROM skills WHERE name = ?", (sk,)).fetchone())

    dst.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

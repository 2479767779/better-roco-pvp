"""Merge browser-exported BWIKI JSON chunks into data/bwiki_pets_s5.json and data/bwiki_skills_s5.json."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA_DIR = ROOT / "data"

PET_STEPS = [
    "step_56.json",
    "step_60.json",
    "step_62.json",
    "step_64.json",
    "step_66.json",
    "step_68.json",
    "step_70.json",
]

SKILL_STEPS = [
    "step_72.json",
    "step_74.json",
    "step_76.json",
    "step_78.json",
    "step_80.json",
    "step_92.json",
    "step_94.json",
    "step_96.json",
    "step_98.json",
]


def load_chunks(outputs_dir: Path, filenames: list[str]) -> list[dict]:
    records: list[dict] = []
    seen_ids: set[str] = set()
    for fname in filenames:
        path = outputs_dir / fname
        if not path.exists():
            raise FileNotFoundError(f"Missing chunk: {path}")
        payload = json.loads(path.read_text(encoding="utf-8"))
        val = payload.get("value", payload)
        keys = val["keys"]
        for row in val["rows"]:
            item = dict(zip(keys, row))
            item_id = str(item.get("id", ""))
            if item_id and item_id in seen_ids:
                continue
            if item_id:
                seen_ids.add(item_id)
            records.append(item)
    return records


def main() -> int:
    parser = argparse.ArgumentParser(description="Merge BWIKI JSON chunks")
    parser.add_argument("--outputs-dir", required=True, help="Directory with step_*.json")
    args = parser.parse_args()

    out_dir = Path(args.outputs_dir)
    pets = load_chunks(out_dir, PET_STEPS)
    skills = load_chunks(out_dir, SKILL_STEPS)

    pets_path = DATA_DIR / "bwiki_pets_s5.json"
    skills_path = DATA_DIR / "bwiki_skills_s5.json"
    pets_path.write_text(json.dumps(pets, ensure_ascii=False, indent=2), encoding="utf-8")
    skills_path.write_text(json.dumps(skills, ensure_ascii=False, indent=2), encoding="utf-8")

    print(f"Merged {len(pets)} pets -> {pets_path}")
    print(f"Merged {len(skills)} skills -> {skills_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

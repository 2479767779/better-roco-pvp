"""Knowledge base loader, type-chart calculator, and OCR fuzzy matcher."""

from __future__ import annotations

import difflib
import json
import re
from pathlib import Path
from typing import Any

from .models import InferredSet, PetData, SkillData

DEFAULT_DATA_DIR = Path(__file__).resolve().parents[2] / "data"


def _clean_text(text: str) -> str:
    """Strip common OCR noise (spaces, gender symbols, stars, punctuation)."""
    cleaned = re.sub(r"[\s♂♀★☆·•:：\-_/\\|()（）\[\]【】]+", "", text or "")
    return cleaned.strip()


class KnowledgeBase:
    """Loads pets, skills, 18-type effectiveness chart, and meta PVP sets."""

    def __init__(self, data_dir: str | Path = DEFAULT_DATA_DIR) -> None:
        self.data_dir = Path(data_dir)
        self.types: list[str] = []
        self.type_chart: dict[str, dict[str, float]] = {}
        self.pets: dict[str, PetData] = {}
        self.skills: dict[str, SkillData] = {}
        self.meta_sets: dict[str, list[dict[str, Any]]] = {}

        self._pet_alias_map: dict[str, str] = {}
        self._skill_alias_map: dict[str, str] = {}
        self._load_all()

    def _load_json(self, filename: str) -> Any:
        path = self.data_dir / filename
        with path.open("r", encoding="utf-8") as f:
            return json.load(f)

    def _load_all(self) -> None:
        tc = self._load_json("type_chart.json")
        self.types = list(tc.get("types", []))
        self.type_chart = dict(tc.get("chart", {}))

        for item in self._load_json("pets.json"):
            pet = PetData(
                id=item["id"],
                name=item["name"],
                aliases=list(item.get("aliases", [])),
                types=list(item.get("types", [])),
                base_stats=dict(item.get("base_stats", {})),
                traits=list(item.get("traits", [])),
                notes=item.get("notes", ""),
            )
            self.pets[pet.name] = pet
            self._pet_alias_map[_clean_text(pet.name)] = pet.name
            for alias in pet.aliases:
                self._pet_alias_map[_clean_text(alias)] = pet.name

        for item in self._load_json("skills.json"):
            skill = SkillData(
                name=item["name"],
                aliases=list(item.get("aliases", [])),
                type=item["type"],
                category=item["category"],
                cost=int(item["cost"]),
                power=int(item["power"]) if item.get("power") is not None else None,
                priority=int(item.get("priority", 0)),
                hits=int(item.get("hits", 1)),
                tags=list(item.get("tags", [])),
                effect_summary=item.get("effect_summary", ""),
            )
            self.skills[skill.name] = skill
            self._skill_alias_map[_clean_text(skill.name)] = skill.name
            for alias in skill.aliases:
                self._skill_alias_map[_clean_text(alias)] = skill.name

        self.meta_sets = dict(self._load_json("meta_sets.json"))

    def match_pet(self, raw_text: str, cutoff: float = 0.6) -> str | None:
        """Match OCR text to a canonical pet name using exact, alias, and fuzzy lookup."""
        key = _clean_text(raw_text)
        if not key:
            return None
        if key in self._pet_alias_map:
            return self._pet_alias_map[key]
        # Substring fallback when OCR captures extra trailing characters (e.g. "鸭吉吉60级")
        for alias_key, canonical in sorted(self._pet_alias_map.items(), key=lambda x: -len(x[0])):
            if len(alias_key) >= 2 and alias_key in key:
                return canonical
        matches = difflib.get_close_matches(key, list(self._pet_alias_map.keys()), n=1, cutoff=cutoff)
        if matches:
            return self._pet_alias_map[matches[0]]
        return None

    def match_skill(self, raw_text: str, cutoff: float = 0.6) -> str | None:
        """Match OCR text to a canonical skill name using exact, alias, and fuzzy lookup."""
        key = _clean_text(raw_text)
        if not key:
            return None
        if key in self._skill_alias_map:
            return self._skill_alias_map[key]
        for alias_key, canonical in sorted(self._skill_alias_map.items(), key=lambda x: -len(x[0])):
            if len(alias_key) >= 2 and alias_key in key:
                return canonical
        matches = difflib.get_close_matches(key, list(self._skill_alias_map.keys()), n=1, cutoff=cutoff)
        if matches:
            return self._skill_alias_map[matches[0]]
        return None

    def get_pet(self, name_or_raw: str) -> PetData | None:
        canonical = self.match_pet(name_or_raw) or name_or_raw
        return self.pets.get(canonical)

    def get_skill(self, name_or_raw: str) -> SkillData | None:
        canonical = self.match_skill(name_or_raw) or name_or_raw
        return self.skills.get(canonical)

    def type_multiplier(self, atk_type: str, def_types: list[str]) -> float:
        """Compute total type multiplier for an attack type against 1 or 2 defending types."""
        if not atk_type or not def_types:
            return 1.0
        row = self.type_chart.get(atk_type, {})
        mult = 1.0
        for dt in def_types:
            mult *= float(row.get(dt, 1.0))
        return round(mult, 4)

    def infer_enemy_sets(
        self,
        enemy_name: str,
        observed_skills: list[str] | None = None,
    ) -> list[InferredSet]:
        """Filter and re-weight popular enemy sets consistent with observed skills."""
        raw_sets = self.meta_sets.get(enemy_name, [])
        if not raw_sets:
            return []

        observed = {s for s in (observed_skills or []) if s}
        matched: list[dict[str, Any]] = []
        for s in raw_sets:
            skill_set = set(s.get("skills", []))
            if observed.issubset(skill_set):
                matched.append(s)

        # If opponent brought a surprise off-meta move, fall back to all sets sorted by popularity
        candidates = matched if matched else raw_sets
        total_pop = sum(float(c.get("popularity", 0.0)) for c in candidates) or 1.0

        results: list[InferredSet] = []
        for c in sorted(candidates, key=lambda x: -float(x.get("popularity", 0.0))):
            skills = list(c.get("skills", []))
            unrevealed = [sk for sk in skills if sk not in observed]
            prob = round(float(c.get("popularity", 0.0)) / total_pop, 3)
            results.append(
                InferredSet(
                    set_name=c.get("set_name", "主流配置"),
                    probability=prob,
                    nature=c.get("nature", ""),
                    skills=skills,
                    unrevealed_skills=unrevealed,
                    playstyle=c.get("playstyle", ""),
                    threat_note=c.get("threat_note", ""),
                )
            )
        return results

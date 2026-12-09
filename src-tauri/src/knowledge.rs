use crate::models::{InferredSet, MetaSetEntry, PetData, SkillData};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct TypeChartFile {
    types: Vec<String>,
    chart: HashMap<String, HashMap<String, f64>>,
}

#[derive(Debug, Clone)]
pub struct KnowledgeBase {
    pub types: Vec<String>,
    pub type_chart: HashMap<String, HashMap<String, f64>>,
    pub pets: HashMap<String, PetData>,
    pub skills: HashMap<String, SkillData>,
    pub meta_sets: HashMap<String, Vec<MetaSetEntry>>,
    pet_alias_map: HashMap<String, String>,
    skill_alias_map: HashMap<String, String>,
}

pub fn clean_text(text: &str) -> String {
    let noise = [
        ' ', '\t', '\r', '\n', '♂', '♀', '★', '☆', '·', '•', ':', '：', '-', '_', '/', '\\',
        '|', '(', ')', '（', '）', '[', ']', '【', '】',
    ];
    text.chars().filter(|c| !noise.contains(c)).collect()
}

fn similarity_ratio(a: &str, b: &str) -> f64 {
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    if ca.is_empty() && cb.is_empty() {
        return 1.0;
    }
    if ca.is_empty() || cb.is_empty() {
        return 0.0;
    }
    // Levenshtein distance similarity
    let m = ca.len();
    let n = cb.len();
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in 0..=m {
        dp[i][0] = i;
    }
    for j in 0..=n {
        dp[0][j] = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = if ca[i - 1] == cb[j - 1] { 0 } else { 1 };
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    let dist = dp[m][n] as f64;
    1.0 - dist / (m.max(n) as f64)
}

pub fn resolve_project_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            if ancestor.join("data").join("type_chart.json").exists() {
                return ancestor.to_path_buf();
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for ancestor in cwd.ancestors() {
        if ancestor.join("data").join("type_chart.json").exists() {
            return ancestor.to_path_buf();
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf()
}

impl KnowledgeBase {
    pub fn load_from_dir(data_dir: &Path) -> Result<Self, String> {
        let tc_str = fs::read_to_string(data_dir.join("type_chart.json"))
            .map_err(|e| format!("Failed to read type_chart.json: {e}"))?;
        let tc: TypeChartFile =
            serde_json::from_str(&tc_str).map_err(|e| format!("Invalid type_chart.json: {e}"))?;

        let pets_str = fs::read_to_string(data_dir.join("pets.json"))
            .map_err(|e| format!("Failed to read pets.json: {e}"))?;
        let pets_list: Vec<PetData> =
            serde_json::from_str(&pets_str).map_err(|e| format!("Invalid pets.json: {e}"))?;

        let skills_str = fs::read_to_string(data_dir.join("skills.json"))
            .map_err(|e| format!("Failed to read skills.json: {e}"))?;
        let skills_list: Vec<SkillData> =
            serde_json::from_str(&skills_str).map_err(|e| format!("Invalid skills.json: {e}"))?;

        let meta_str = fs::read_to_string(data_dir.join("meta_sets.json"))
            .map_err(|e| format!("Failed to read meta_sets.json: {e}"))?;
        let meta_sets: HashMap<String, Vec<MetaSetEntry>> =
            serde_json::from_str(&meta_str).map_err(|e| format!("Invalid meta_sets.json: {e}"))?;

        let mut pets = HashMap::new();
        let mut pet_alias_map = HashMap::new();
        for pet in pets_list {
            pet_alias_map.insert(clean_text(&pet.name), pet.name.clone());
            for alias in &pet.aliases {
                pet_alias_map.insert(clean_text(alias), pet.name.clone());
            }
            pets.insert(pet.name.clone(), pet);
        }

        let mut skills = HashMap::new();
        let mut skill_alias_map = HashMap::new();
        for sk in skills_list {
            skill_alias_map.insert(clean_text(&sk.name), sk.name.clone());
            for alias in &sk.aliases {
                skill_alias_map.insert(clean_text(alias), sk.name.clone());
            }
            skills.insert(sk.name.clone(), sk);
        }

        Ok(Self {
            types: tc.types,
            type_chart: tc.chart,
            pets,
            skills,
            meta_sets,
            pet_alias_map,
            skill_alias_map,
        })
    }

    fn match_from_map(
        raw_text: &str,
        alias_map: &HashMap<String, String>,
        cutoff: f64,
    ) -> Option<String> {
        let key = clean_text(raw_text);
        if key.is_empty() {
            return None;
        }
        if let Some(exact) = alias_map.get(&key) {
            return Some(exact.clone());
        }
        let mut keys: Vec<&String> = alias_map.keys().collect();
        keys.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        for alias_key in &keys {
            if alias_key.chars().count() >= 2 && key.contains(alias_key.as_str()) {
                return alias_map.get(*alias_key).cloned();
            }
        }
        let mut best_score = 0.0;
        let mut best_name = None;
        for (alias_key, canonical) in alias_map {
            let score = similarity_ratio(&key, alias_key);
            if score >= cutoff && score > best_score {
                best_score = score;
                best_name = Some(canonical.clone());
            }
        }
        best_name
    }

    pub fn match_pet(&self, raw_text: &str) -> Option<String> {
        Self::match_from_map(raw_text, &self.pet_alias_map, 0.55)
    }

    pub fn match_skill(&self, raw_text: &str) -> Option<String> {
        Self::match_from_map(raw_text, &self.skill_alias_map, 0.55)
    }

    pub fn get_pet(&self, name_or_raw: &str) -> Option<&PetData> {
        let canonical = self.match_pet(name_or_raw)?;
        self.pets.get(&canonical)
    }

    pub fn get_skill(&self, name_or_raw: &str) -> Option<&SkillData> {
        let canonical = self.match_skill(name_or_raw)?;
        self.skills.get(&canonical)
    }

    pub fn type_multiplier(&self, atk_type: &str, def_types: &[String]) -> f64 {
        if atk_type.is_empty() || def_types.is_empty() {
            return 1.0;
        }
        let Some(row) = self.type_chart.get(atk_type) else {
            return 1.0;
        };
        let mut mult = 1.0;
        for dt in def_types {
            mult *= row.get(dt).copied().unwrap_or(1.0);
        }
        (mult * 10000.0).round() / 10000.0
    }

    pub fn infer_enemy_sets(&self, enemy_name: &str, observed_skills: &[String]) -> Vec<InferredSet> {
        let Some(raw_sets) = self.meta_sets.get(enemy_name) else {
            return Vec::new();
        };
        let observed: HashSet<&str> = observed_skills
            .iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();

        let matched: Vec<&MetaSetEntry> = raw_sets
            .iter()
            .filter(|s| {
                let set_skills: HashSet<&str> = s.skills.iter().map(String::as_str).collect();
                observed.is_subset(&set_skills)
            })
            .collect();

        let mut candidates: Vec<&MetaSetEntry> = if matched.is_empty() {
            raw_sets.iter().collect()
        } else {
            matched
        };
        candidates.sort_by(|a, b| {
            b.popularity
                .partial_cmp(&a.popularity)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let total_pop: f64 = candidates.iter().map(|c| c.popularity).sum();
        let denom = if total_pop > 0.0 { total_pop } else { 1.0 };

        candidates
            .into_iter()
            .map(|c| {
                let unrevealed = c
                    .skills
                    .iter()
                    .filter(|sk| !observed.contains(sk.as_str()))
                    .cloned()
                    .collect();
                InferredSet {
                    set_name: c.set_name.clone(),
                    probability: ((c.popularity / denom) * 1000.0).round() / 1000.0,
                    nature: c.nature.clone(),
                    skills: c.skills.clone(),
                    unrevealed_skills: unrevealed,
                    playstyle: c.playstyle.clone(),
                    threat_note: c.threat_note.clone(),
                }
            })
            .collect()
    }
}

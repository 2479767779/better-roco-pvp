use crate::models::{AbilityData, InferredSet, MarkData, MetaSetEntry, PetData, SkillData};
use rusqlite::{Connection, OpenFlags};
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
    pub pet_learnsets: HashMap<String, Vec<String>>,
    pub abilities: Vec<AbilityData>,
    pub marks: Vec<MarkData>,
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

        let db_path = data_dir.join("roco_world.db");
        if db_path.exists() {
            return Self::load_from_sqlite(&db_path, tc);
        }
        Self::load_from_json_fallback(data_dir, tc)
    }

    fn load_from_sqlite(db_path: &Path, tc: TypeChartFile) -> Result<Self, String> {
        let conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("Failed to open {}: {e}", db_path.display()))?;

        let mut pets = HashMap::new();
        let mut pet_alias_map = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT id, name, aliases_json, types_json, hp, atk, matk, def, mdef, spd, traits_json, evo_chain, notes FROM pets")
                .map_err(|e| format!("SQLite pets query error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let aliases_json: String = row.get(2)?;
                    let types_json: String = row.get(3)?;
                    let traits_json: String = row.get(10)?;
                    let mut base_stats = HashMap::new();
                    base_stats.insert("hp".to_string(), row.get(4)?);
                    base_stats.insert("atk".to_string(), row.get(5)?);
                    base_stats.insert("matk".to_string(), row.get(6)?);
                    base_stats.insert("def".to_string(), row.get(7)?);
                    base_stats.insert("mdef".to_string(), row.get(8)?);
                    base_stats.insert("spd".to_string(), row.get(9)?);
                    Ok(PetData {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        aliases: serde_json::from_str(&aliases_json).unwrap_or_default(),
                        types: serde_json::from_str(&types_json).unwrap_or_else(|_| vec!["普通".into()]),
                        base_stats,
                        traits: serde_json::from_str(&traits_json).unwrap_or_default(),
                        evo_chain: row.get(11)?,
                        notes: row.get(12)?,
                    })
                })
                .map_err(|e| format!("SQLite pets map error: {e}"))?;

            for r in rows {
                let pet = r.map_err(|e| format!("SQLite pet row error: {e}"))?;
                pet_alias_map.insert(clean_text(&pet.name), pet.name.clone());
                for alias in &pet.aliases {
                    pet_alias_map.insert(clean_text(alias), pet.name.clone());
                }
                pets.insert(pet.name.clone(), pet);
            }
        }

        let mut skills = HashMap::new();
        let mut skill_alias_map = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT name, aliases_json, skill_type, category, cost, power, priority, hits, tags_json, effect_summary FROM skills")
                .map_err(|e| format!("SQLite skills query error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let aliases_json: String = row.get(1)?;
                    let tags_json: String = row.get(8)?;
                    Ok(SkillData {
                        name: row.get(0)?,
                        aliases: serde_json::from_str(&aliases_json).unwrap_or_default(),
                        skill_type: row.get(2)?,
                        category: row.get(3)?,
                        cost: row.get(4)?,
                        power: row.get(5)?,
                        priority: row.get(6)?,
                        hits: row.get(7)?,
                        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                        effect_summary: row.get(9)?,
                    })
                })
                .map_err(|e| format!("SQLite skills map error: {e}"))?;

            for r in rows {
                let sk = r.map_err(|e| format!("SQLite skill row error: {e}"))?;
                skill_alias_map.insert(clean_text(&sk.name), sk.name.clone());
                for alias in &sk.aliases {
                    skill_alias_map.insert(clean_text(alias), sk.name.clone());
                }
                skills.insert(sk.name.clone(), sk);
            }
        }

        let mut pet_learnsets: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT pet_name, skill_name FROM pet_skills")
                .map_err(|e| format!("SQLite pet_skills error: {e}"))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| format!("SQLite pet_skills map error: {e}"))?;
            for r in rows {
                let (pname, sname) = r.map_err(|e| format!("SQLite pet_skill row error: {e}"))?;
                pet_learnsets.entry(pname).or_default().push(sname);
            }
        }

        let mut abilities = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT name, description FROM abilities ORDER BY name")
                .map_err(|e| format!("SQLite abilities error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(AbilityData {
                        name: row.get(0)?,
                        description: row.get(1)?,
                    })
                })
                .map_err(|e| format!("SQLite abilities map error: {e}"))?;
            for r in rows {
                abilities.push(r.map_err(|e| format!("SQLite ability row error: {e}"))?);
            }
        }

        let mut marks = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT name, description FROM marks ORDER BY name")
                .map_err(|e| format!("SQLite marks error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(MarkData {
                        name: row.get(0)?,
                        description: row.get(1)?,
                    })
                })
                .map_err(|e| format!("SQLite marks map error: {e}"))?;
            for r in rows {
                marks.push(r.map_err(|e| format!("SQLite mark row error: {e}"))?);
            }
        }

        let mut meta_sets: HashMap<String, Vec<MetaSetEntry>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT pet_name, set_name, popularity, nature, ivs_json, skills_json, playstyle, threat_note FROM meta_sets")
                .map_err(|e| format!("SQLite meta_sets error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let ivs_json: String = row.get(4)?;
                    let skills_json: String = row.get(5)?;
                    Ok((
                        row.get::<_, String>(0)?,
                        MetaSetEntry {
                            set_name: row.get(1)?,
                            popularity: row.get(2)?,
                            nature: row.get(3)?,
                            ivs: serde_json::from_str(&ivs_json).unwrap_or_default(),
                            skills: serde_json::from_str(&skills_json).unwrap_or_default(),
                            playstyle: row.get(6)?,
                            threat_note: row.get(7)?,
                        },
                    ))
                })
                .map_err(|e| format!("SQLite meta_sets map error: {e}"))?;
            for r in rows {
                let (pname, entry) = r.map_err(|e| format!("SQLite meta_set row error: {e}"))?;
                meta_sets.entry(pname).or_default().push(entry);
            }
        }

        Ok(Self {
            types: tc.types,
            type_chart: tc.chart,
            pets,
            skills,
            pet_learnsets,
            abilities,
            marks,
            meta_sets,
            pet_alias_map,
            skill_alias_map,
        })
    }

    fn load_from_json_fallback(data_dir: &Path, tc: TypeChartFile) -> Result<Self, String> {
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
            pet_learnsets: HashMap::new(),
            abilities: Vec::new(),
            marks: Vec::new(),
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
        // 1. Exact match
        if let Some(exact) = alias_map.get(&key) {
            return Some(exact.clone());
        }
        // 2. High-confidence similarity BEFORE substring fallback (prevents short 2-char names from stealing 4-char OCR typos)
        let mut best_score = 0.0;
        let mut best_name = None;
        for (alias_key, canonical) in alias_map {
            let score = similarity_ratio(&key, alias_key);
            if score > best_score {
                best_score = score;
                best_name = Some(canonical.clone());
            }
        }
        if best_score >= 0.72 {
            return best_name;
        }
        // 3. Longest substring match (for trailing garbage like "鸭吉吉60级")
        let mut keys: Vec<&String> = alias_map.keys().collect();
        keys.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
        for alias_key in &keys {
            if alias_key.chars().count() >= 2 && key.contains(alias_key.as_str()) {
                return alias_map.get(*alias_key).cloned();
            }
        }
        // 4. General fuzzy fallback
        if best_score >= cutoff {
            return best_name;
        }
        None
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

    /// Compute type effectiveness multiplier following Roco Kingdom: World's
    /// "additive weakness, multiplicative resistance" rule (1x->2, 2x->3; 1r->0.5, 2r->0.25).
    pub fn type_multiplier(&self, atk_type: &str, def_types: &[String]) -> f64 {
        if atk_type.is_empty() || def_types.is_empty() {
            return 1.0;
        }
        let Some(row) = self.type_chart.get(atk_type) else {
            return 1.0;
        };
        let mut weak_count: i32 = 0;
        let mut resist_count: i32 = 0;
        for dt in def_types {
            let v = row.get(dt).copied().unwrap_or(1.0);
            if v > 1.5 {
                weak_count += 1;
            } else if v < 0.75 {
                resist_count += 1;
            }
        }
        if weak_count > resist_count {
            1.0 + (weak_count - resist_count) as f64
        } else if resist_count > weak_count {
            0.5_f64.powi(resist_count - weak_count)
        } else {
            1.0
        }
    }

    pub fn infer_enemy_sets(&self, enemy_name: &str, observed_skills: &[String]) -> Vec<InferredSet> {
        let observed: HashSet<&str> = observed_skills
            .iter()
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .collect();

        if let Some(raw_sets) = self.meta_sets.get(enemy_name) {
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

            return candidates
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
                .collect();
        }

        // Fallback for all 460+ pets via learnset pool
        let Some(learnable) = self.pet_learnsets.get(enemy_name) else {
            return Vec::new();
        };
        let pet_types: Vec<String> = self
            .pets
            .get(enemy_name)
            .map(|p| p.types.clone())
            .unwrap_or_default();

        let mut scored: Vec<(&SkillData, i32)> = learnable
            .iter()
            .filter_map(|sn| self.skills.get(sn))
            .map(|sk| {
                let mut sc = sk.power.unwrap_or(0);
                if pet_types.iter().any(|t| t == &sk.skill_type) {
                    sc += 45;
                }
                if matches!(sk.category.as_str(), "防御" | "状态") {
                    sc += 55;
                }
                if sk.cost <= 2 {
                    sc += 15;
                }
                (sk, sc)
            })
            .collect();
        scored.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));

        let mut top_skills: Vec<String> = scored.into_iter().take(6).map(|(s, _)| s.name.clone()).collect();
        for obs in &observed {
            if !top_skills.iter().any(|s| s == obs) {
                top_skills.insert(0, (*obs).to_string());
            }
        }
        top_skills.truncate(6);
        let unrevealed = top_skills
            .iter()
            .filter(|sk| !observed.contains(sk.as_str()))
            .cloned()
            .collect();

        vec![InferredSet {
            set_name: "图鉴可学高威胁推测".to_string(),
            probability: 1.0,
            nature: "按图鉴可学池推演".to_string(),
            skills: top_skills,
            unrevealed_skills: unrevealed,
            playstyle: format!("基于 {} 条可学技能池筛选高威胁本系与状态技", learnable.len()),
            threat_note: "该精灵暂无手写主流配置模板，以下为其最危险的可学招式范围".to_string(),
        }]
    }
}

use crate::effects::{compile_skill, CompiledSkill, MacroCategory, RawSkillRow};
use crate::math::BaseStats;
use rand::seq::SliceRandom;
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct TypeChartFile {
    types: Vec<String>,
    chart: HashMap<String, HashMap<String, f64>>,
}

#[derive(Debug, Clone)]
pub struct PetSpecies {
    pub id: usize,
    pub name: String,
    pub types: Vec<String>,
    pub base_stats: BaseStats,
    pub traits: Vec<String>,
    pub learnset: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct MetaSetTemplate {
    pub set_name: String,
    pub popularity: f64,
    pub nature: String,
    pub ivs: Vec<String>,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeamSlotSpec {
    pub pet_name: String,
    #[serde(default)]
    pub nature: String,
    #[serde(default)]
    pub ivs: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub bloodline: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomMatchupConfig {
    #[serde(default)]
    pub p1_team: Vec<TeamSlotSpec>,
    #[serde(default)]
    pub p2_team: Vec<TeamSlotSpec>,
    #[serde(default)]
    pub p1_magic: String,
    #[serde(default)]
    pub p2_magic: String,
}

#[derive(Debug, Clone)]
pub struct SimDatabase {
    pub types: Vec<String>,
    pub type_chart: HashMap<String, HashMap<String, f64>>,
    pub pets: Vec<PetSpecies>,
    pub pet_by_name: HashMap<String, usize>,
    pub skills: Vec<CompiledSkill>,
    pub skill_by_name: HashMap<String, usize>,
    pub meta_sets: HashMap<String, Vec<MetaSetTemplate>>,
}

pub fn resolve_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            let cand = ancestor.join("data");
            if cand.join("type_chart.json").exists() && cand.join("roco_world.db").exists() {
                return cand;
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for ancestor in cwd.ancestors() {
        let cand = ancestor.join("data");
        if cand.join("type_chart.json").exists() && cand.join("roco_world.db").exists() {
            return cand;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or(Path::new("."))
        .join("data")
}

impl SimDatabase {
    pub fn load_default() -> Result<Self, String> {
        Self::load_from_dir(&resolve_data_dir())
    }

    pub fn load_from_dir(data_dir: &Path) -> Result<Self, String> {
        let tc_str = fs::read_to_string(data_dir.join("type_chart.json"))
            .map_err(|e| format!("Failed to read type_chart.json: {e}"))?;
        let tc: TypeChartFile =
            serde_json::from_str(&tc_str).map_err(|e| format!("Invalid type_chart.json: {e}"))?;

        let db_path = data_dir.join("roco_world.db");
        let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("Failed to open {}: {e}", db_path.display()))?;

        // 1. Skills
        let mut skills = Vec::new();
        let mut skill_by_name = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT name, skill_type, category, cost, power, priority, hits, tags_json, effect_summary FROM skills ORDER BY name")
                .map_err(|e| format!("SQLite skills query error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let tags_json: String = row.get(7)?;
                    Ok(RawSkillRow {
                        name: row.get(0)?,
                        skill_type: row.get(1)?,
                        category: row.get(2)?,
                        cost: row.get(3)?,
                        power: row.get(4)?,
                        priority: row.get(5)?,
                        hits: row.get(6)?,
                        tags: serde_json::from_str(&tags_json).unwrap_or_default(),
                        effect_summary: row.get(8)?,
                    })
                })
                .map_err(|e| format!("SQLite skills map error: {e}"))?;
            for r in rows {
                let raw = r.map_err(|e| format!("SQLite skill row error: {e}"))?;
                let id = skills.len();
                let compiled = compile_skill(id, &raw);
                skill_by_name.insert(compiled.name.clone(), id);
                skills.push(compiled);
            }
        }

        // 2. Pet learnsets
        let mut learnset_names: HashMap<String, Vec<usize>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT pet_name, skill_name FROM pet_skills")
                .map_err(|e| format!("SQLite pet_skills error: {e}"))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| format!("SQLite pet_skills map error: {e}"))?;
            for r in rows {
                let (pname, sname) = r.map_err(|e| format!("SQLite pet_skill row error: {e}"))?;
                if let Some(&sid) = skill_by_name.get(&sname) {
                    learnset_names.entry(pname).or_default().push(sid);
                }
            }
        }

        // 3. Pets
        let mut pets = Vec::new();
        let mut pet_by_name = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT name, types_json, hp, atk, matk, def, mdef, spd, traits_json FROM pets ORDER BY name")
                .map_err(|e| format!("SQLite pets query error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let name: String = row.get(0)?;
                    let types_json: String = row.get(1)?;
                    let traits_json: String = row.get(8)?;
                    Ok((
                        name,
                        serde_json::from_str::<Vec<String>>(&types_json)
                            .unwrap_or_else(|_| vec!["普通".into()]),
                        BaseStats {
                            hp: row.get(2)?,
                            atk: row.get(3)?,
                            matk: row.get(4)?,
                            def: row.get(5)?,
                            mdef: row.get(6)?,
                            spd: row.get(7)?,
                        },
                        serde_json::from_str::<Vec<String>>(&traits_json).unwrap_or_default(),
                    ))
                })
                .map_err(|e| format!("SQLite pets map error: {e}"))?;
            for r in rows {
                let (name, types, base_stats, traits) =
                    r.map_err(|e| format!("SQLite pet row error: {e}"))?;
                let id = pets.len();
                let learnset = learnset_names.remove(&name).unwrap_or_default();
                pet_by_name.insert(name.clone(), id);
                pets.push(PetSpecies {
                    id,
                    name,
                    types,
                    base_stats,
                    traits,
                    learnset,
                });
            }
        }

        // 4. Meta sets
        let mut meta_sets: HashMap<String, Vec<MetaSetTemplate>> = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT pet_name, set_name, popularity, nature, ivs_json, skills_json FROM meta_sets")
                .map_err(|e| format!("SQLite meta_sets error: {e}"))?;
            let rows = stmt
                .query_map([], |row| {
                    let ivs_json: String = row.get(4)?;
                    let skills_json: String = row.get(5)?;
                    let iv_map: HashMap<String, i32> =
                        serde_json::from_str(&ivs_json).unwrap_or_default();
                    let mut ivs: Vec<String> = iv_map
                        .into_iter()
                        .filter(|(_, v)| *v > 0)
                        .map(|(k, _)| k)
                        .collect();
                    ivs.sort();
                    ivs.truncate(3);
                    Ok((
                        row.get::<_, String>(0)?,
                        MetaSetTemplate {
                            set_name: row.get(1)?,
                            popularity: row.get(2)?,
                            nature: row.get(3)?,
                            ivs,
                            skills: serde_json::from_str(&skills_json).unwrap_or_default(),
                        },
                    ))
                })
                .map_err(|e| format!("SQLite meta_sets map error: {e}"))?;
            for r in rows {
                let (pname, tpl) = r.map_err(|e| format!("SQLite meta_set row error: {e}"))?;
                meta_sets.entry(pname).or_default().push(tpl);
            }
        }

        Ok(Self {
            types: tc.types,
            type_chart: tc.chart,
            pets,
            pet_by_name,
            skills,
            skill_by_name,
            meta_sets,
        })
    }

    pub fn pet_id(&self, name: &str) -> Option<usize> {
        self.pet_by_name.get(name).copied()
    }

    pub fn skill_id(&self, name: &str) -> Option<usize> {
        self.skill_by_name.get(name).copied()
    }

    /// Infer up to 4 plausible skill IDs for an opponent pet from observed skills + meta_sets + learnset.
    pub fn infer_likely_skills(&self, pet_name: &str, observed: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        for &sid in observed {
            if seen.insert(sid) {
                out.push(sid);
            }
        }
        if out.len() >= 4 {
            out.truncate(4);
            return out;
        }

        if let Some(sets) = self.meta_sets.get(pet_name) {
            let best_set = sets
                .iter()
                .filter(|s| {
                    let set_ids: HashSet<usize> = s
                        .skills
                        .iter()
                        .filter_map(|n| self.skill_by_name.get(n).copied())
                        .collect();
                    observed.iter().all(|id| set_ids.contains(id))
                })
                .max_by(|a, b| {
                    a.popularity
                        .partial_cmp(&b.popularity)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .or_else(|| sets.first());

            if let Some(s) = best_set {
                for sk_name in &s.skills {
                    if let Some(&sid) = self.skill_by_name.get(sk_name) {
                        if seen.insert(sid) {
                            out.push(sid);
                            if out.len() >= 4 {
                                return out;
                            }
                        }
                    }
                }
            }
        }

        if let Some(&pid) = self.pet_by_name.get(pet_name) {
            let pet = &self.pets[pid];
            let mut scored: Vec<(usize, i32)> = pet
                .learnset
                .iter()
                .filter(|&&sid| !seen.contains(&sid))
                .map(|&sid| {
                    let sk = &self.skills[sid];
                    let mut sc = sk.power.unwrap_or(0);
                    if pet.types.iter().any(|t| t == &sk.skill_type) {
                        sc += 45;
                    }
                    if matches!(sk.macro_cat, MacroCategory::Defense | MacroCategory::Status) {
                        sc += 55;
                    }
                    if sk.cost <= 2 {
                        sc += 15;
                    }
                    (sid, sc)
                })
                .collect();
            scored.sort_by(|a, b| b.1.cmp(&a.1));
            for (sid, _) in scored {
                if seen.insert(sid) {
                    out.push(sid);
                    if out.len() >= 4 {
                        break;
                    }
                }
            }
        }

        // Universal fallback if pet has no learnset in DB
        for fallback_name in ["防御", "音波弹", "快速移动", "当头棒喝"] {
            if out.len() >= 4 {
                break;
            }
            if let Some(&sid) = self.skill_by_name.get(fallback_name) {
                if seen.insert(sid) {
                    out.push(sid);
                }
            }
        }
        out.truncate(4);
        out
    }

    pub fn default_meta_team_a(&self) -> Vec<TeamSlotSpec> {
        vec![
            TeamSlotSpec {
                pet_name: "鸭吉吉".into(),
                nature: "胆小".into(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec![
                    "音波弹".into(),
                    "热身运动".into(),
                    "羽翼庇护".into(),
                    "快速移动".into(),
                ],
                bloodline: "翼".into(),
            },
            TeamSlotSpec {
                pet_name: "贝古斯".into(),
                nature: "淘气".into(),
                ivs: vec!["hp".into(), "def".into(), "atk".into()],
                skills: vec![
                    "固守反击".into(),
                    "当头棒喝".into(),
                    "怨念".into(),
                    "热身运动".into(),
                ],
                bloodline: "地".into(),
            },
            TeamSlotSpec {
                pet_name: "星光熠熠".into(),
                nature: "胆小".into(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec![
                    "雷暴".into(),
                    "快速移动".into(),
                    "羽翼庇护".into(),
                    "星陨降临".into(),
                ],
                bloodline: "电".into(),
            },
            TeamSlotSpec {
                pet_name: "恶魔狼".into(),
                nature: "爽朗".into(),
                ivs: vec!["hp".into(), "atk".into(), "spd".into()],
                skills: vec![
                    "暗影突袭".into(),
                    "冰霜利爪".into(),
                    "快速移动".into(),
                    "当头棒喝".into(),
                ],
                bloodline: "恶".into(),
            },
            TeamSlotSpec {
                pet_name: "卡瓦重".into(),
                nature: "淘气".into(),
                ivs: vec!["hp".into(), "def".into(), "mdef".into()],
                skills: vec![
                    "速冻印记".into(),
                    "水柱喷射".into(),
                    "固守反击".into(),
                    "冰霜利爪".into(),
                ],
                bloodline: "水".into(),
            },
            TeamSlotSpec {
                pet_name: "烈火战神".into(),
                nature: "保守".into(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec![
                    "爆裂火球".into(),
                    "炽热冲锋".into(),
                    "热身运动".into(),
                    "固守反击".into(),
                ],
                bloodline: "火".into(),
            },
        ]
    }

    pub fn default_meta_team_b(&self) -> Vec<TeamSlotSpec> {
        vec![
            TeamSlotSpec {
                pet_name: "音速犬".into(),
                nature: "爽朗".into(),
                ivs: vec!["hp".into(), "atk".into(), "spd".into()],
                skills: vec![
                    "当头棒喝".into(),
                    "炽热冲锋".into(),
                    "快速移动".into(),
                    "固守反击".into(),
                ],
                bloodline: "火".into(),
            },
            TeamSlotSpec {
                pet_name: "丽莎布布".into(),
                nature: "温和".into(),
                ivs: vec!["hp".into(), "matk".into(), "mdef".into()],
                skills: vec![
                    "光能聚集".into(),
                    "光合作用".into(),
                    "盛开".into(),
                    "防御".into(),
                ],
                bloodline: "草".into(),
            },
            TeamSlotSpec {
                pet_name: "奇丽花".into(),
                nature: "保守".into(),
                ivs: vec!["hp".into(), "matk".into(), "mdef".into()],
                skills: vec![
                    "光能聚集".into(),
                    "毒针".into(),
                    "棘刺".into(),
                    "怨念".into(),
                ],
                bloodline: "草".into(),
            },
            TeamSlotSpec {
                pet_name: "古卷执政官".into(),
                nature: "胆小".into(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec![
                    "星陨降临".into(),
                    "无畏之心".into(),
                    "摇篮曲".into(),
                    "空间压迫".into(),
                ],
                bloodline: "幻".into(),
            },
            TeamSlotSpec {
                pet_name: "锤头怪".into(),
                nature: "固执".into(),
                ivs: vec!["hp".into(), "atk".into(), "def".into()],
                skills: vec![
                    "截拳".into(),
                    "防反".into(),
                    "鸣沙陷阱".into(),
                    "飞踢".into(),
                ],
                bloodline: "武".into(),
            },
            TeamSlotSpec {
                pet_name: "海枝枝".into(),
                nature: "胆小".into(),
                ivs: vec!["hp".into(), "matk".into(), "spd".into()],
                skills: vec![
                    "水柱喷射".into(),
                    "泡沫幻影".into(),
                    "极速冷冻".into(),
                    "水星水".into(),
                ],
                bloodline: "水".into(),
            },
        ]
    }

    pub fn is_placeholder_stats(s: &BaseStats) -> bool {
        s.hp == 105 && s.atk == 95 && s.matk == 95 && s.def == 85 && s.mdef == 85 && s.spd == 95
    }

    fn base_name_prefix(pet_name: &str) -> &str {
        pet_name
            .trim()
            .split(['（', '('])
            .next()
            .unwrap_or("")
            .trim()
    }

    pub fn boss_evolved_form_name(pet_name: &str) -> Option<&'static str> {
        const PAIRS: &[(&str, &str)] = &[
            ("迪莫", "圣光迪莫"),
            ("魔力猫", "叶冕魔力猫"),
            ("火神", "烈火战神"),
            ("水灵", "圣水守护"),
            ("鸭吉吉", "鸭吉吉国王"),
            ("岚鸟", "霜翼领主"),
            ("晶石蜗", "钻石蜗"),
            ("音速犬", "风暴战犬"),
            ("千棘盔", "千棘海针"),
            ("幽影树", "幻影荆棘"),
            ("蹦蹦花", "蹦蹦果"),
            ("花魁蜂后", "女王蜂"),
            ("彩蝶鲨", "神谕鲨"),
            ("奇丽花", "奇丽果"),
            ("布克棱岩", "迷嶂布莱克"),
            ("恶魔狼", "恶魔狼王"),
            ("仪式巨像", "祭礼巨像"),
            ("白金独角兽", "彩虹独角兽"),
            ("雪影娃娃", "雪影冰灵"),
            ("爵士鹿", "波普鹿"),
            ("梦想三三", "奇梦咪"),
            ("伊兰亚龙", "伊兰龙"),
            ("棋骑士", "棋契陛下"),
            ("棋齐垒", "棋契陛下"),
            ("棋祈督", "棋契陛下"),
            ("棋绮后", "棋契陛下"),
            ("圣剑-X", "圣剑骑士"),
        ];
        let base = Self::base_name_prefix(pet_name);
        PAIRS.iter().find(|(k, _)| *k == base).map(|(_, v)| *v)
    }

    pub fn is_boss_evolved_form(pet_name: &str) -> bool {
        const BOSS_FORMS: &[&str] = &[
            "圣光迪莫",
            "叶冕魔力猫",
            "烈火战神",
            "圣水守护",
            "鸭吉吉国王",
            "霜翼领主",
            "钻石蜗",
            "风暴战犬",
            "千棘海针",
            "幻影荆棘",
            "蹦蹦果",
            "女王蜂",
            "神谕鲨",
            "奇丽果",
            "迷嶂布莱克",
            "迷障布莱克",
            "恶魔狼王",
            "祭礼巨像",
            "彩虹独角兽",
            "雪影冰灵",
            "波普鹿",
            "奇梦咪",
            "伊兰龙",
            "棋契陛下",
            "圣剑骑士",
            "超能阿布",
        ];
        let base = Self::base_name_prefix(pet_name);
        BOSS_FORMS.contains(&base)
    }

    pub fn can_use_evolution_power(pet_name: &str) -> bool {
        Self::boss_evolved_form_name(pet_name).is_some() || Self::is_boss_evolved_form(pet_name)
    }

    pub fn team_has_boss_capable_pet(team: &[TeamSlotSpec]) -> bool {
        team.iter().any(|s| Self::can_use_evolution_power(&s.pet_name))
    }

    fn build_random_slot(&self, pid: usize, rng: &mut ChaCha8Rng) -> TeamSlotSpec {
        let natures = ["胆小", "保守", "爽朗", "固执", "大胆", "淘气", "温和", "平衡"];
        let iv_presets = [
            ["hp", "matk", "spd"],
            ["hp", "atk", "spd"],
            ["hp", "def", "mdef"],
            ["hp", "atk", "def"],
        ];

        let pet = &self.pets[pid];
        let mut attacks: Vec<usize> = pet
            .learnset
            .iter()
            .copied()
            .filter(|&sid| self.skills[sid].macro_cat == MacroCategory::Attack)
            .collect();
        let mut others: Vec<usize> = pet
            .learnset
            .iter()
            .copied()
            .filter(|&sid| self.skills[sid].macro_cat != MacroCategory::Attack)
            .collect();
        attacks.shuffle(rng);
        others.shuffle(rng);

        let mut chosen = Vec::with_capacity(4);
        for sid in attacks.iter().take(2) {
            chosen.push(*sid);
        }
        for sid in others.iter().take(2) {
            if !chosen.contains(sid) {
                chosen.push(*sid);
            }
        }
        for &sid in attacks.iter().chain(others.iter()) {
            if chosen.len() >= 4 {
                break;
            }
            if !chosen.contains(&sid) {
                chosen.push(sid);
            }
        }

        let nature = *natures.choose(rng).unwrap_or(&"平衡");
        let iv_pick = iv_presets.choose(rng).unwrap_or(&["hp", "matk", "spd"]);
        TeamSlotSpec {
            pet_name: pet.name.clone(),
            nature: nature.to_string(),
            ivs: iv_pick.iter().map(|s| s.to_string()).collect(),
            skills: chosen
                .into_iter()
                .map(|sid| self.skills[sid].name.clone())
                .collect(),
            bloodline: pet.types.first().cloned().unwrap_or_else(|| "普通".into()),
        }
    }

    pub fn random_valid_team(&self, rng: &mut ChaCha8Rng, size: usize) -> Vec<TeamSlotSpec> {
        let mut eligible: Vec<usize> = self
            .pets
            .iter()
            .filter(|p| {
                p.learnset.len() >= 4
                    && !Self::is_placeholder_stats(&p.base_stats)
                    && !Self::is_boss_evolved_form(&p.name)
            })
            .map(|p| p.id)
            .collect();
        eligible.shuffle(rng);

        eligible
            .into_iter()
            .take(size)
            .map(|pid| self.build_random_slot(pid, rng))
            .collect()
    }

    pub fn random_valid_team_for_magic(
        &self,
        rng: &mut ChaCha8Rng,
        size: usize,
        magic: &str,
    ) -> Vec<TeamSlotSpec> {
        if magic.trim() != "进化之力" || size == 0 {
            return self.random_valid_team(rng, size);
        }

        let mut boss_pool: Vec<usize> = self
            .pets
            .iter()
            .filter(|p| {
                p.learnset.len() >= 4
                    && !Self::is_placeholder_stats(&p.base_stats)
                    && Self::boss_evolved_form_name(&p.name).is_some()
            })
            .map(|p| p.id)
            .collect();
        boss_pool.shuffle(rng);

        let mut general_pool: Vec<usize> = self
            .pets
            .iter()
            .filter(|p| {
                p.learnset.len() >= 4
                    && !Self::is_placeholder_stats(&p.base_stats)
                    && !Self::is_boss_evolved_form(&p.name)
            })
            .map(|p| p.id)
            .collect();
        general_pool.shuffle(rng);

        let mut chosen_ids: Vec<usize> = Vec::with_capacity(size);
        if let Some(&boss_pid) = boss_pool.first() {
            chosen_ids.push(boss_pid);
        }
        for pid in general_pool {
            if chosen_ids.len() >= size {
                break;
            }
            if !chosen_ids.contains(&pid) {
                chosen_ids.push(pid);
            }
        }
        chosen_ids.shuffle(rng);
        chosen_ids
            .into_iter()
            .map(|pid| self.build_random_slot(pid, rng))
            .collect()
    }

    pub fn random_team_and_magic(
        &self,
        rng: &mut ChaCha8Rng,
        size: usize,
    ) -> (Vec<TeamSlotSpec>, String) {
        let magic = if rng.gen_bool(0.5) {
            "进化之力".to_string()
        } else {
            "愿力强化".to_string()
        };
        let team = self.random_valid_team_for_magic(rng, size, &magic);
        (team, magic)
    }

    pub fn normalize_team_specs(&self, specs: &[TeamSlotSpec]) -> Vec<TeamSlotSpec> {
        let mut out = Vec::with_capacity(6);
        for spec in specs {
            let trimmed = spec.pet_name.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(&pid) = self.pet_by_name.get(trimmed) else {
                continue;
            };
            let pet = &self.pets[pid];
            let mut valid_ids = Vec::with_capacity(4);
            for sname in &spec.skills {
                if let Some(&sid) = self.skill_by_name.get(sname.trim()) {
                    if !valid_ids.contains(&sid) {
                        valid_ids.push(sid);
                        if valid_ids.len() >= 4 {
                            break;
                        }
                    }
                }
            }
            if valid_ids.len() < 4 {
                let filled = self.infer_likely_skills(&pet.name, &valid_ids);
                valid_ids = filled;
            }
            let skills = valid_ids
                .into_iter()
                .map(|sid| self.skills[sid].name.clone())
                .collect();
            let nature = if spec.nature.trim().is_empty() {
                "平衡".to_string()
            } else {
                spec.nature.trim().to_string()
            };
            let ivs = if spec.ivs.is_empty() {
                vec!["hp".into(), "matk".into(), "spd".into()]
            } else {
                spec.ivs.iter().take(3).cloned().collect()
            };
            let bloodline = if spec.bloodline.trim().is_empty() {
                pet.types.first().cloned().unwrap_or_else(|| "普通".into())
            } else {
                spec.bloodline.trim().to_string()
            };
            out.push(TeamSlotSpec {
                pet_name: pet.name.clone(),
                nature,
                ivs,
                skills,
                bloodline,
            });
            if out.len() >= 6 {
                break;
            }
        }
        out
    }

    pub fn resolve_matchup(
        &self,
        cfg: &CustomMatchupConfig,
        rng: &mut ChaCha8Rng,
    ) -> (Vec<TeamSlotSpec>, Vec<TeamSlotSpec>, String, String) {
        let norm_magic = |m: &str| -> String {
            if m.trim() == "进化之力" {
                "进化之力".to_string()
            } else {
                "愿力强化".to_string()
            }
        };
        let mut m1 = norm_magic(&cfg.p1_magic);
        let mut m2 = norm_magic(&cfg.p2_magic);

        let mut p1 = self.normalize_team_specs(&cfg.p1_team);
        let mut p2 = self.normalize_team_specs(&cfg.p2_team);
        if p1.is_empty() {
            p1 = self.random_valid_team_for_magic(rng, 6, &m1);
        } else if m1 == "进化之力" && !Self::team_has_boss_capable_pet(&p1) {
            m1 = "愿力强化".to_string();
        }
        if p2.is_empty() {
            p2 = self.random_valid_team_for_magic(rng, 6, &m2);
        } else if m2 == "进化之力" && !Self::team_has_boss_capable_pet(&p2) {
            m2 = "愿力强化".to_string();
        }
        (p1, p2, m1, m2)
    }
}

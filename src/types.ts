export interface SkillSlotState {
  slot: number;
  raw_name: string;
  name: string;
  cost: number | null;
  live_power: number | null;
  raw_power: string;
}

export interface UnitState {
  raw_name: string;
  name: string;
  level: number;
  hp_current: number | null;
  hp_max: number | null;
  hp_percent: number | null;
  energy: number | null;
  energy_max: number | null;
}

export type BattleScene =
  | "Overworld"
  | "LeadSelection"
  | "BattleTurnReady"
  | "BattleAnimation"
  | "SwitchMenu"
  | "ForcedSwitch"
  | "EnemyFainted";

export interface SpeedCompareReading {
  self_speed: number | null;
  enemy_speed_range: [number, number] | null;
  self_speed_trend?: string | null;
  raw_self?: string;
  raw_enemy?: string;
}

export interface BannerEvent {
  side: string;
  kind: string;
  pet_name: string;
  skill_name: string | null;
  cost: number | null;
  raw_text: string;
  timestamp: string;
}

export interface AutoTeamSlot {
  pet_name: string;
  hp_max: number | null;
  inferred_hp_iv: boolean | null;
}

export interface BattleState {
  scene: BattleScene;
  self_unit: UnitState;
  enemy_unit: UnitState;
  self_skills: SkillSlotState[];
  enemy_observed_skills: string[];
  banner_events: BannerEvent[];
  enemy_revealed_pets: string[];
  auto_team_pets: string[];
  auto_team_slots?: AutoTeamSlot[];
  enemy_defense_on_cd?: boolean;
  speed_compare?: SpeedCompareReading | null;
  self_exact_speed?: number | null;
  enemy_exact_speed_range?: [number, number] | null;
  self_fainted_count?: number;
  enemy_fainted_count?: number;
  self_fainted_pets?: string[];
  enemy_fainted_pets?: string[];
  frame_size: [number, number];
  timestamp: string;
}

export interface DamageEstimate {
  min_dmg: number;
  max_dmg: number;
  min_pct: number;
  max_pct: number;
  type_mult: number;
  stab: number;
  effective_power: number;
  is_ko_guaranteed: boolean;
  is_ko_possible: boolean;
}

export interface SkillEvaluation {
  slot: number;
  name: string;
  skill_type: string;
  category: string;
  cost: number;
  live_power: number | null;
  affordable: boolean;
  score: number;
  expected_ev?: number | null;
  worst_case_score?: number | null;
  type_mult: number | null;
  damage: DamageEstimate | null;
  reason: string;
}

export interface InferredSet {
  set_name: string;
  probability: number;
  nature: string;
  skills: string[];
  unrevealed_skills: string[];
  playstyle: string;
  threat_note: string;
}

export interface EnemyThreat {
  skill: string;
  type: string;
  cost: number;
  usable_now: boolean;
  min_dmg: number;
  max_dmg: number;
  min_pct: number;
  max_pct: number;
  type_mult: number;
  is_ko_possible: boolean;
}

export interface SwitchCandidate {
  pet_name: string;
  types: string[];
  defensive_mult: number;
  offensive_mult: number;
  speed_est: number;
  score: number;
  reason: string;
}

export interface TeamPetBuild {
  pet_name: string;
  nature: string;
  ivs: string[];
  skills: string[];
  bloodline: string;
  is_boss_form: boolean;
  hp_max_override?: number | null;
  exact_speed?: number | null;
}

export interface UserTeamConfig {
  team_name: string;
  slots: TeamPetBuild[];
}

export interface MetaTeamSlot {
  pet_name: string;
  role: string;
  nature: string;
  ivs: string[];
  skills: string[];
  bloodline: string;
  note: string;
}

export interface MetaTeamPreset {
  id: string;
  name: string;
  tier: string;
  season: string;
  playstyle: string;
  summary: string;
  tips: string[];
  slots: MetaTeamSlot[];
}

export interface AbilityData {
  name: string;
  description: string;
}

export interface MarkData {
  name: string;
  description: string;
}

export interface PetData {
  id: string;
  name: string;
  aliases: string[];
  types: string[];
  base_stats: Record<string, number>;
  traits: string[];
  evo_chain: string;
  notes: string;
}

export interface SkillData {
  name: string;
  aliases: string[];
  type: string;
  category: string;
  cost: number;
  power: number | null;
  priority: number;
  hits: number;
  tags: string[];
  effect_summary: string;
}

export interface HudBadge {
  id: string;
  x: number;
  y: number;
  kind: "skill" | "enemy" | "summary" | "switch" | string;
  rank: number | null;
  title: string;
  detail: string;
  accent: "best" | "ko" | "warn" | "neutral" | string;
}

export interface KillLineInfo {
  enemy_phys_power_needed: number;
  enemy_magic_power_needed: number;
  self_phys_power_needed: number;
  self_magic_power_needed: number;
}

export interface EnemyCounterSkill {
  name: string;
  category: string;
  cost: number;
  effect_summary: string;
  is_observed: boolean;
}

export interface WishImpactPreview {
  bloodline: string;
  category: string;
  type_mult: number;
  base_min_pct: number;
  base_max_pct: number;
  counter_min_pct: number;
  counter_max_pct: number;
  counter_can_ko: boolean;
}

export interface SimActionRec {
  label: string;
  action_kind: string;
  visit_pct: number;
  winrate_pct: number;
}

export interface SimAdvice {
  engine_label: string;
  winrate_pct: number;
  top_actions: SimActionRec[];
}

export interface BattleAdvice {
  self_name: string;
  self_types: string[];
  enemy_name: string;
  enemy_types: string[];
  speed_comparison: string;
  self_speed_est: number;
  enemy_speed_range: [number, number];
  matchup_notes: string[];
  inferred_sets: InferredSet[];
  enemy_top_threats: EnemyThreat[];
  skill_evaluations: SkillEvaluation[];
  switch_recommendations: SwitchCandidate[];
  tactical_notes?: string[];
  kill_line?: KillLineInfo | null;
  enemy_counter_pool?: EnemyCounterSkill[];
  wish_impact?: WishImpactPreview | null;
  sim_advice?: SimAdvice | null;
  summary: string;
}

export interface ReplaySummary {
  match_id: string;
  filename: string;
  started_at: string;
  turn_count: number;
  outcome: string;
  self_team: string[];
  enemy_revealed_pets: string[];
}

export interface HudStatusPayload {
  active: boolean;
  window_found: boolean;
  window_title: string;
  width: number;
  height: number;
}

export interface AnalysisPayload {
  state: BattleState;
  advice: BattleAdvice;
  hud_badges: HudBadge[];
  recent_events: BannerEvent[];
  live_team?: UserTeamConfig | null;
  is_random_team_mode?: boolean;
  source_label: string;
  latency_ms: number;
}

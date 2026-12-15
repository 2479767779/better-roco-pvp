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
  | "BattleAnimation";

export interface BannerEvent {
  side: string;
  kind: string;
  pet_name: string;
  skill_name: string | null;
  cost: number | null;
  raw_text: string;
  timestamp: string;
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
  enemy_defense_on_cd?: boolean;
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
}

export interface UserTeamConfig {
  team_name: string;
  slots: TeamPetBuild[];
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

export interface AnalysisPayload {
  state: BattleState;
  advice: BattleAdvice;
  hud_badges: HudBadge[];
  recent_events: BannerEvent[];
  source_label: string;
  latency_ms: number;
}

export interface RlTrainingMeta {
  status: string;
  updated_at: string;
  updates_completed: number;
  total_updates: number;
  envs: number;
  rollout_steps: number;
  lr: number;
  obs_dim: number;
  hidden: number;
  num_actions: number;
  param_count: number;
  best_score: number;
  best_vs_random: number;
  best_vs_heuristic: number;
  total_env_steps: number;
  elapsed_sec: number;
  steps_per_sec: number;
  onnx_bytes: number;
  json_bytes: number;
}

export interface RlHistoryPoint {
  update: number;
  stage: string;
  total_steps: number;
  vs_random_wr: number;
  vs_random_games: number;
  vs_heuristic_wr: number;
  vs_heuristic_games: number;
  value_loss: number;
  entropy: number;
  steps_per_sec: number;
}

export interface ArenaBenchmarkItem {
  p1_kind: string;
  p2_kind: string;
  p1_name: string;
  p2_name: string;
  mode: string;
  games: number;
  p1_wins: number;
  p1_winrate: number;
  p2_wins: number;
  draws: number;
  avg_turns: number;
  steps_per_sec: number;
}

export interface BattleTraceTurn {
  turn: number;
  events: string[];
}

export interface BattleTraceRecord {
  title: string;
  p1_name: string;
  p2_name: string;
  mode: string;
  winner: string;
  total_turns: number;
  turns: BattleTraceTurn[];
}

export interface DbSyncStats {
  total_pets: number;
  real_stats_pets: number;
  placeholder_pets: number;
  total_skills: number;
  total_learnsets: number;
  learnset_pets: number;
  total_abilities: number;
  by_source?: Record<string, number>;
  synced_at?: string;
}

export interface RlDashboardData {
  meta: RlTrainingMeta;
  history: RlHistoryPoint[];
  db_stats?: DbSyncStats;
  arena_benchmarks: ArenaBenchmarkItem[];
  traces: BattleTraceRecord[];
  generated_at?: string;
  server?: {
    running: boolean;
    pid: number | null;
    logs: string[];
  };
}

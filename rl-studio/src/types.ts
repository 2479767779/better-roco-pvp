export interface CatalogPet {
  name: string;
  types: string[];
  hp: number;
  atk: number;
  matk: number;
  def: number;
  mdef: number;
  spd: number;
  total: number;
  is_real: boolean;
  can_boss_evolve?: boolean;
  boss_form?: string | null;
  is_boss_form?: boolean;
  traits: string[];
  learnset: string[];
  default_skills: string[];
}

export interface CatalogSkill {
  name: string;
  type: string;
  category: string;
  cost: number;
  power: number | null;
  priority: number;
  effect_summary: string;
}

export interface TeamSlotSpec {
  pet_name: string;
  nature: string;
  ivs: string[];
  skills: string[];
  bloodline: string;
}

export interface TeamPreset {
  id: string;
  name: string;
  magic: string;
  builtin?: boolean;
  team: TeamSlotSpec[];
  saved_at?: string;
}

export interface CatalogData {
  pets: CatalogPet[];
  skills: Record<string, CatalogSkill>;
  natures: string[];
  presets: TeamPreset[];
}

export interface MatchupState {
  p1_team: TeamSlotSpec[];
  p2_team: TeamSlotSpec[];
  p1_magic: "愿力强化" | "进化之力";
  p2_magic: "愿力强化" | "进化之力";
}

export interface RlTrainingMeta {
  status: string;
  updated_at: string;
  updates_completed: number;
  total_updates: number;
  envs: number;
  rollout_steps: number;
  lr: number;
  team_mode?: string;
  matchup_summary?: string;
  resumed?: boolean;
  protect_champion?: boolean;
  champion_score_before?: number | null;
  promoted?: boolean;
  exp_samples?: number;
  bc_weight?: number;
  last_bc_loss?: number;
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
  p1_magic?: string;
  p2_magic?: string;
  p1_lineup?: string[];
  p2_lineup?: string[];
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

export interface ExperienceMatchMeta {
  time: string;
  source: string;
  matchup: string;
  winner: string;
  turns: number;
  games: number;
  steps_added: number;
  winner_steps: number;
}

export interface ExperienceStats {
  total_steps: number;
  winner_steps: number;
  file_bytes: number;
  total_matches: number;
  recent_matches: ExperienceMatchMeta[];
}

export interface CheckpointItem {
  filename: string;
  size_bytes: number;
  updated_at: string;
  metadata: Record<string, unknown>;
}

export interface CheckpointsResponse {
  champion: CheckpointItem | null;
  checkpoints: CheckpointItem[];
}

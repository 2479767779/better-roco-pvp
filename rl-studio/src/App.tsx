import { useEffect, useMemo, useState } from "react";
import {
  LossEntropyChart,
  StudioErrorBoundary,
  TraceReplayViewer,
  WinRateChart,
} from "./components/ChartsAndReplay";
import { LineupCard } from "./components/LineupCard";
import { PetPickerModal } from "./components/PetPickerModal";
import type {
  BattleTraceRecord,
  CatalogData,
  CheckpointsResponse,
  ExperienceStats,
  MatchupState,
  RlDashboardData,
  TeamSlotSpec,
} from "./types";

type StudioTab = "arena" | "train" | "warehouse";
type TeamMode = "random" | "custom_mixed" | "custom" | "mixed";

const TEAM_MODES: Array<{ id: TeamMode; label: string; hint: string }> = [
  { id: "random", label: "全随机 6v6（主力训练）", hint: "双方每局全随机抽取 6 宠与配招，泛化最强" },
  { id: "custom_mixed", label: "主全随机 + 25%自定义", hint: "75% 全随机 6v6 + 25% 靶向练习自定义配对" },
  { id: "custom", label: "纯自定义配对", hint: "固定使用下方 P1 / P2 阵容与队伍魔法训练" },
  { id: "mixed", label: "混合课程 (70%随机+30%天梯)", hint: "随机对局与主流天梯体系交替训练" },
];

const AGENT_OPTIONS = [
  { value: "neural", label: "NeuralAgent (PPO 策略网)" },
  { value: "neural_mcts", label: "NeuralMctsAgent (PPO+IS-MCTS)" },
  { value: "mcts", label: "ISMctsAgent (纯蒙特卡洛树)" },
  { value: "heuristic", label: "HeuristicAgent (启发式教练)" },
  { value: "random", label: "RandomAgent (随机基准)" },
];

function formatBytes(bytes: number): string {
  if (!bytes) return "-";
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function normalizeReport(raw: unknown): RlDashboardData | null {
  if (!raw || typeof raw !== "object") return null;
  const obj = raw as Partial<RlDashboardData>;
  if (!obj.meta || typeof obj.meta !== "object") return null;
  return {
    ...obj,
    meta: obj.meta,
    history: Array.isArray(obj.history) ? obj.history : [],
    arena_benchmarks: Array.isArray(obj.arena_benchmarks) ? obj.arena_benchmarks : [],
    traces: Array.isArray(obj.traces) ? obj.traces : [],
  };
}

function StudioInner() {
  const [tab, setTab] = useState<StudioTab>("arena");
  const [serverLive, setServerLive] = useState(false);
  const [catalog, setCatalog] = useState<CatalogData>({
    pets: [],
    skills: {},
    natures: ["胆小", "保守", "爽朗", "固执", "大胆", "淘气", "温和", "慎重", "平衡"],
    presets: [],
  });
  const [report, setReport] = useState<RlDashboardData | null>(null);

  // Matchup editor state (default: full random on both sides as primary training)
  const [p1Random, setP1Random] = useState(true);
  const [p2Random, setP2Random] = useState(true);
  const [p1Team, setP1Team] = useState<TeamSlotSpec[]>([]);
  const [p2Team, setP2Team] = useState<TeamSlotSpec[]>([]);
  const [p1Magic, setP1Magic] = useState<"愿力强化" | "进化之力">("愿力强化");
  const [p2Magic, setP2Magic] = useState<"愿力强化" | "进化之力">("愿力强化");

  // Modal state
  const [pickerState, setPickerState] = useState<{ side: "P1" | "P2"; slot: number } | null>(null);

  // Instant Arena Battle state
  const [p1Agent, setP1Agent] = useState("neural");
  const [p2Agent, setP2Agent] = useState("heuristic");
  const [battleSeed, setBattleSeed] = useState<number>(42);
  const [saveExpOnBattle, setSaveExpOnBattle] = useState(true);
  const [battleLoading, setBattleLoading] = useState(false);
  const [instantTrace, setInstantTrace] = useState<BattleTraceRecord | null>(null);
  const [battleMsg, setBattleMsg] = useState("");

  // Experience & Checkpoints state
  const [expStats, setExpStats] = useState<ExperienceStats>({
    total_steps: 0,
    winner_steps: 0,
    file_bytes: 0,
    total_matches: 0,
    recent_matches: [],
  });
  const [distillLoading, setDistillLoading] = useState(false);
  const [checkpoints, setCheckpoints] = useState<CheckpointsResponse>({
    champion: null,
    checkpoints: [],
  });

  // Training controls
  const [teamMode, setTeamMode] = useState<TeamMode>("random");
  const [updatesInput, setUpdatesInput] = useState(120);
  const [envsInput, setEnvsInput] = useState(32);
  const [lrInput, setLrInput] = useState(0.0004);
  const [trainSeedInput, setTrainSeedInput] = useState(42);
  const [resumeTrain, setResumeTrain] = useState(true);
  const [protectChampion, setProtectChampion] = useState(true);
  const [useExperience, setUseExperience] = useState(true);
  const [bcWeightInput, setBcWeightInput] = useState(0.2);
  const [trainMsg, setTrainMsg] = useState("");
  const [presetNameInput, setPresetNameInput] = useState("");
  const [warehouseMsg, setWarehouseMsg] = useState("");

  async function fetchCatalog() {
    try {
      const res = await fetch("/api/catalog");
      if (res.ok) {
        const json = (await res.json()) as CatalogData;
        setCatalog(json);
      }
    } catch {
      // ignore
    }
  }

  async function fetchMatchup() {
    try {
      const res = await fetch("/api/matchup");
      if (res.ok) {
        const m = (await res.json()) as MatchupState;
        if (m.p1_team?.length) {
          setP1Team(m.p1_team);
        }
        if (m.p2_team?.length) {
          setP2Team(m.p2_team);
        }
        setP1Magic(m.p1_magic === "进化之力" ? "进化之力" : "愿力强化");
        setP2Magic(m.p2_magic === "进化之力" ? "进化之力" : "愿力强化");
      }
    } catch {
      // ignore
    }
  }

  async function fetchExperience() {
    try {
      const res = await fetch("/api/experience");
      if (res.ok) {
        setExpStats((await res.json()) as ExperienceStats);
      }
    } catch {
      // ignore
    }
  }

  async function fetchCheckpoints() {
    try {
      const res = await fetch("/api/checkpoints");
      if (res.ok) {
        setCheckpoints((await res.json()) as CheckpointsResponse);
      }
    } catch {
      // ignore
    }
  }

  async function fetchReport() {
    try {
      const ctrl = new AbortController();
      const timer = window.setTimeout(() => ctrl.abort(), 1600);
      const res = await fetch("/api/report", { signal: ctrl.signal });
      window.clearTimeout(timer);
      if (res.ok) {
        const raw = await res.json();
        const norm = normalizeReport(raw);
        if (norm) {
          setReport(norm);
        } else if (raw && typeof raw === "object" && "server" in raw) {
          setReport((prev) =>
            prev ? { ...prev, server: (raw as RlDashboardData).server ?? prev.server } : prev
          );
        }
        setServerLive(true);
        return;
      }
    } catch {
      setServerLive(false);
    }
  }

  useEffect(() => {
    fetchCatalog();
    fetchMatchup();
    fetchReport();
    fetchExperience();
    fetchCheckpoints();
  }, []);

  const isRunning = Boolean(report?.server?.running || report?.meta?.status === "running");

  useEffect(() => {
    const interval = window.setInterval(() => {
      fetchReport();
      if (!isRunning) {
        fetchCheckpoints();
      }
    }, isRunning ? 1500 : 5000);
    return () => window.clearInterval(interval);
  }, [isRunning]);

  function buildPayloadMatchup(): MatchupState {
    return {
      p1_team: p1Random ? [] : p1Team,
      p2_team: p2Random ? [] : p2Team,
      p1_magic: p1Magic,
      p2_magic: p2Magic,
    };
  }

  function randomFillSide(side: "P1" | "P2") {
    const magic = side === "P1" ? p1Magic : p2Magic;
    const realPool = catalog.pets.filter(
      (p) => p.learnset.length >= 4 && p.is_real && !p.is_boss_form
    );
    const source = realPool.length >= 6 ? realPool : catalog.pets.filter((p) => p.learnset.length >= 4);
    if (source.length === 0) return;
    const picked: TeamSlotSpec[] = [];
    const used = new Set<string>();
    const ivPresets = [
      ["hp", "matk", "spd"],
      ["hp", "atk", "spd"],
      ["hp", "def", "mdef"],
    ];
    const toSpec = (pet: (typeof source)[number]): TeamSlotSpec => ({
      pet_name: pet.name,
      nature: catalog.natures[Math.floor(Math.random() * catalog.natures.length)] || "平衡",
      ivs: ivPresets[Math.floor(Math.random() * ivPresets.length)],
      skills: pet.default_skills.slice(0, 4),
      bloodline: pet.types[0] || "普通",
    });

    if (magic === "进化之力") {
      const bossPool = source.filter((p) => p.can_boss_evolve);
      if (bossPool.length > 0) {
        const bp = bossPool[Math.floor(Math.random() * bossPool.length)];
        used.add(bp.name);
        picked.push(toSpec(bp));
      }
    }

    let guard = 0;
    while (picked.length < 6 && guard < 200) {
      guard++;
      const pet = source[Math.floor(Math.random() * source.length)];
      if (!pet || used.has(pet.name)) continue;
      used.add(pet.name);
      picked.push(toSpec(pet));
    }
    if (side === "P1") {
      setP1Random(false);
      setP1Team(picked);
      if (teamMode === "random") setTeamMode("custom_mixed");
    } else {
      setP2Random(false);
      setP2Team(picked);
      if (teamMode === "random") setTeamMode("custom_mixed");
    }
  }

  function addBossPetToSide(side: "P1" | "P2") {
    const curTeam = side === "P1" ? p1Team : p2Team;
    const existing = new Set(curTeam.map((s) => s.pet_name));
    const bossPool = catalog.pets.filter(
      (p) => p.learnset.length >= 4 && p.is_real && p.can_boss_evolve && !p.is_boss_form && !existing.has(p.name)
    );
    const fallbackPool = catalog.pets.filter((p) => p.can_boss_evolve);
    const pool = bossPool.length > 0 ? bossPool : fallbackPool;
    if (pool.length === 0) return;
    const pet = pool[Math.floor(Math.random() * pool.length)];
    const spec: TeamSlotSpec = {
      pet_name: pet.name,
      nature: "胆小",
      ivs: ["hp", "matk", "spd"],
      skills: pet.default_skills.slice(0, 4),
      bloodline: pet.types[0] || "普通",
    };
    const next = curTeam.length < 6 ? [...curTeam, spec] : [spec, ...curTeam.slice(1)];
    if (side === "P1") {
      setP1Random(false);
      setP1Team(next);
    } else {
      setP2Random(false);
      setP2Team(next);
    }
    if (teamMode === "random") setTeamMode("custom_mixed");
  }

  function importPresetToSide(side: "P1" | "P2", presetId: string) {
    const preset = catalog.presets.find((p) => p.id === presetId);
    if (!preset) return;
    const cloned = preset.team.slice(0, 6).map((s) => ({
      ...s,
      ivs: [...s.ivs],
      skills: [...s.skills],
    }));
    const mag = preset.magic === "进化之力" ? "进化之力" : "愿力强化";
    if (side === "P1") {
      setP1Random(false);
      setP1Team(cloned);
      setP1Magic(mag);
    } else {
      setP2Random(false);
      setP2Team(cloned);
      setP2Magic(mag);
    }
    if (teamMode === "random") setTeamMode("custom_mixed");
  }

  function resetAllRandom() {
    setP1Random(true);
    setP2Random(true);
    setP1Magic("愿力强化");
    setP2Magic("愿力强化");
    setTeamMode("random");
    setBattleMsg("已切回双端全随机 6v6（主力训练模式）");
  }

  async function saveSideAsPreset(side: "P1" | "P2", explicitName?: string) {
    const team = side === "P1" ? p1Team : p2Team;
    const magic = side === "P1" ? p1Magic : p2Magic;
    if (team.length === 0) {
      setWarehouseMsg(`${side} 当前没有自定义精灵可保存`);
      return;
    }
    const name =
      explicitName?.trim() ||
      window.prompt(`请输入要保存的 ${side} 阵容名称：`, `${side} 自定义 (${team[0].pet_name}等)`) ||
      "";
    if (!name.trim()) return;
    try {
      const res = await fetch("/api/teams", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "save", name: name.trim(), magic, team }),
      });
      const json = await res.json();
      if (json.ok) {
        setCatalog((c) => ({ ...c, presets: json.presets || c.presets }));
        setWarehouseMsg(`已保存阵容「${name.trim()}」`);
      }
    } catch {
      setWarehouseMsg("保存阵容失败，请检查 :8765 后端");
    }
  }

  async function deletePreset(id: string) {
    try {
      const res = await fetch("/api/teams", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "delete", id }),
      });
      const json = await res.json();
      if (json.ok) {
        setCatalog((c) => ({ ...c, presets: json.presets || c.presets }));
      }
    } catch {
      // ignore
    }
  }

  async function handleRunInstantBattle() {
    setBattleLoading(true);
    setBattleMsg("");
    const useCustom = !p1Random || !p2Random || p1Magic !== "愿力强化" || p2Magic !== "愿力强化";
    const mode = useCustom ? "custom" : "random";
    try {
      const res = await fetch("/api/battle", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          p1_agent: p1Agent,
          p2_agent: p2Agent,
          mode,
          seed: battleSeed,
          save_exp: saveExpOnBattle,
          matchup: buildPayloadMatchup(),
        }),
      });
      const json = await res.json();
      if (json.ok && json.trace) {
        setInstantTrace(json.trace);
        if (json.exp_stats) setExpStats(json.exp_stats);
        const expNote = json.exp_saved_steps
          ? ` · +${json.exp_saved_steps} 步已写入训练经验池`
          : "";
        setBattleMsg(
          `单局模拟完成 (${json.elapsed_ms} ms · 模式: ${useCustom ? "自定义/半随机" : "全随机 6v6"}${expNote})`
        );
        setBattleSeed((s) => s + 1);
      } else {
        setBattleMsg(json.message || "单局对战运行失败");
      }
    } catch {
      setBattleMsg("无法连接本地后端 :8765，请确认已运行 python rl/dashboard_server.py");
    } finally {
      setBattleLoading(false);
    }
  }

  async function handleDistillMcts(games = 6) {
    setDistillLoading(true);
    setTrainMsg("");
    try {
      const res = await fetch("/api/experience", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "distill", games }),
      });
      const j = await res.json();
      if (j.ok) {
        if (j.exp_stats) setExpStats(j.exp_stats);
        setTrainMsg(`已完成 ${j.games} 局 MCTS 专家自采样，新增 ${j.added_steps} 步经验 (${j.elapsed_ms} ms)`);
      } else {
        setTrainMsg(j.message || "采样失败");
      }
    } catch {
      setTrainMsg("采样失败，请检查 :8765 后端");
    } finally {
      setDistillLoading(false);
    }
  }

  async function handleClearExperience() {
    try {
      const res = await fetch("/api/experience", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "clear" }),
      });
      const j = await res.json();
      if (j.ok && j.exp_stats) {
        setExpStats(j.exp_stats);
        setTrainMsg("已清空本地模拟经验池");
      }
    } catch {
      // ignore
    }
  }

  async function handleSaveMatchupOnly() {
    try {
      const res = await fetch("/api/matchup", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(buildPayloadMatchup()),
      });
      if (res.ok) {
        setBattleMsg("已保存当前 P1 / P2 配对配置至 data/models/custom_matchup.json");
      }
    } catch {
      setBattleMsg("保存配对失败");
    }
  }

  async function handleStartTrain() {
    setTrainMsg("");
    const matchup = buildPayloadMatchup();
    try {
      const res = await fetch("/api/train", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          updates: updatesInput,
          envs: envsInput,
          lr: lrInput,
          seed: trainSeedInput,
          team_mode: teamMode,
          resume: resumeTrain,
          protect_champion: protectChampion,
          use_experience: useExperience,
          bc_weight: bcWeightInput,
          matchup,
        }),
      });
      const j = await res.json();
      setTrainMsg(j.message || "已发送训练请求");
      fetchReport();
      fetchCheckpoints();
    } catch {
      setTrainMsg("未检测到本地训练后端 :8765，请运行 python rl/dashboard_server.py");
    }
  }

  async function handleStopTrain() {
    try {
      const res = await fetch("/api/stop", { method: "POST" });
      const j = await res.json();
      setTrainMsg(j.message || "已停止训练");
      fetchReport();
    } catch {
      // ignore
    }
  }

  const bossMap = useMemo(() => {
    const map: Record<string, string> = {};
    for (const p of catalog.pets) {
      if (p.can_boss_evolve) {
        map[p.name] = p.boss_form || "首领形态";
      }
    }
    return map;
  }, [catalog.pets]);

  const matchupSummaryText = useMemo(() => {
    const p1Desc = p1Random
      ? `P1 全随机6宠 (${p1Magic})`
      : p1Team.length > 0
      ? `P1 ${p1Team[0].pet_name}等${p1Team.length}宠 (${p1Magic})`
      : `P1 未选(回退全随机 · ${p1Magic})`;
    const p2Desc = p2Random
      ? `P2 全随机6宠 (${p2Magic})`
      : p2Team.length > 0
      ? `P2 ${p2Team[0].pet_name}等${p2Team.length}宠 (${p2Magic})`
      : `P2 未选(回退全随机 · ${p2Magic})`;
    return `${p1Desc}  VS  ${p2Desc}`;
  }, [p1Random, p2Random, p1Team, p2Team, p1Magic, p2Magic]);

  const meta = report?.meta;
  const db = report?.db_stats;
  const history = report?.history ?? [];
  const benchmarks = report?.arena_benchmarks ?? [];
  const traces = report?.traces ?? [];
  const latestPt = history[history.length - 1];

  return (
    <div className="studio-wrap">
      <header className="studio-topbar">
        <div className="studio-brand">
          <span>⚔️ Roco RL Studio</span>
          <span className="studio-brand-badge">独立开发训练端 · 不随桌面成品交付</span>
        </div>

        <nav className="studio-nav">
          <button
            className={`nav-btn ${tab === "arena" ? "active" : ""}`}
            onClick={() => setTab("arena")}
          >
            对战引擎 &amp; 配对编辑
          </button>
          <button
            className={`nav-btn ${tab === "train" ? "active" : ""}`}
            onClick={() => setTab("train")}
          >
            自博弈训练监控
          </button>
          <button
            className={`nav-btn ${tab === "warehouse" ? "active" : ""}`}
            onClick={() => setTab("warehouse")}
          >
            配置仓库 ({catalog.presets.length})
          </button>
        </nav>

        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <span className="pill">
            📚 经验池: {expStats.total_matches} 局 / {expStats.total_steps} 步
          </span>
          <span className={`pill ${serverLive ? "live" : "warn"}`}>
            {serverLive ? "● 引擎后端已连接 :8765" : "○ 未连接 :8765"}
          </span>
          {isRunning && (
            <span className="pill accent">
              训练中 {meta?.updates_completed ?? 0}/{meta?.total_updates ?? 0}
            </span>
          )}
        </div>
      </header>

      {tab === "arena" && (
        <>
          <section className="card hero-card">
            <div>
              <div className="eyebrow">ROCO RL STUDIO · 对战引擎</div>
              <div className="hero-title">全随机主力练兵 &amp; 可编辑阵容对抗</div>
              <div className="hero-sub">
                默认以<b>全随机 6v6</b>作为主要训练分布以保证泛化能力；同时支持在下方像 Showdown 一样自由编排 P1 / P2 精灵、配招、性格与队伍魔法进行单局试跑或针对性混训。
              </div>
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button className="btn" onClick={resetAllRandom}>
                一键恢复全随机
              </button>
              <button className="btn" onClick={handleSaveMatchupOnly}>
                保存当前配对
              </button>
              <button className="btn primary" onClick={() => setTab("train")}>
                进入训练控制台 →
              </button>
            </div>
          </section>

          <div className="notice-banner">
            <span>
              <b>实测规则已校准：</b>Lv60 5★ Formula v3 · 全随机仅抽 <b>520 只真实种族值精灵</b>并 <b>50%/50% 随机抽选「愿力强化」与「进化之力」</b>（进化之力必保底 ≥1 只可首领化精灵）。
            </span>
            <span className="pill warn">{matchupSummaryText}</span>
          </div>

          <section className="card control-bar">
            <div style={{ display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center" }}>
              <span style={{ fontSize: 12, fontWeight: 700, color: "var(--muted)" }}>P1 AI:</span>
              <select className="select" value={p1Agent} onChange={(e) => setP1Agent(e.target.value)}>
                {AGENT_OPTIONS.map((a) => (
                  <option key={a.value} value={a.value}>
                    {a.label}
                  </option>
                ))}
              </select>
              <span style={{ fontSize: 12, fontWeight: 700, color: "var(--muted)" }}>VS P2 AI:</span>
              <select className="select" value={p2Agent} onChange={(e) => setP2Agent(e.target.value)}>
                {AGENT_OPTIONS.map((a) => (
                  <option key={a.value} value={a.value}>
                    {a.label}
                  </option>
                ))}
              </select>
              <label style={{ fontSize: 12, color: "var(--muted)", display: "flex", alignItems: "center", gap: 4 }}>
                Seed:
                <input
                  className="input"
                  type="number"
                  style={{ width: 78 }}
                  value={battleSeed}
                  onChange={(e) => setBattleSeed(Number(e.target.value))}
                />
              </label>
            </div>

            <div style={{ display: "flex", gap: 10, alignItems: "center", flexWrap: "wrap" }}>
              <label style={{ fontSize: 12, display: "flex", alignItems: "center", gap: 5, cursor: "pointer" }}>
                <input
                  type="checkbox"
                  checked={saveExpOnBattle}
                  onChange={(e) => setSaveExpOnBattle(e.target.checked)}
                />
                自动收录本局至经验池
              </label>
              <button className="btn dark" onClick={handleRunInstantBattle} disabled={battleLoading}>
                {battleLoading ? "正在 Rust 引擎推演..." : "⚔️ 开始单局对决"}
              </button>
              <button className="btn primary" onClick={() => setTab("train")}>
                🚀 去启动本配置自博弈训练
              </button>
            </div>
          </section>

          {battleMsg && (
            <div style={{ fontSize: 12, fontWeight: 700, color: "#15803d", paddingLeft: 4 }}>
              {battleMsg}
            </div>
          )}

          <section className="lineup-grid-2">
            <LineupCard
              side="P1"
              isRandomMode={p1Random}
              onToggleRandom={(rand) => {
                setP1Random(rand);
                if (!rand && teamMode === "random") setTeamMode("custom_mixed");
              }}
              team={p1Team}
              magic={p1Magic}
              presets={catalog.presets}
              bossMap={bossMap}
              onChangeMagic={setP1Magic}
              onClickSlot={(slot) => setPickerState({ side: "P1", slot })}
              onClearSlot={(idx) => setP1Team((prev) => prev.filter((_, i) => i !== idx))}
              onFillRandom={() => randomFillSide("P1")}
              onAddBossPet={() => addBossPetToSide("P1")}
              onImportPreset={(id) => importPresetToSide("P1", id)}
              onSavePreset={() => saveSideAsPreset("P1")}
            />

            <LineupCard
              side="P2"
              isRandomMode={p2Random}
              onToggleRandom={(rand) => {
                setP2Random(rand);
                if (!rand && teamMode === "random") setTeamMode("custom_mixed");
              }}
              team={p2Team}
              magic={p2Magic}
              presets={catalog.presets}
              bossMap={bossMap}
              onChangeMagic={setP2Magic}
              onClickSlot={(slot) => setPickerState({ side: "P2", slot })}
              onClearSlot={(idx) => setP2Team((prev) => prev.filter((_, i) => i !== idx))}
              onFillRandom={() => randomFillSide("P2")}
              onAddBossPet={() => addBossPetToSide("P2")}
              onImportPreset={(id) => importPresetToSide("P2", id)}
              onSavePreset={() => saveSideAsPreset("P2")}
            />
          </section>

          <section className="card">
            <div style={{ fontWeight: 800, fontSize: 15, marginBottom: 10 }}>
              单局实时推演回放（Rust `arena.exe` 真实模拟）
            </div>
            {instantTrace ? (
              <TraceReplayViewer traces={[instantTrace]} />
            ) : (
              <div className="empty-box">
                尚未进行即时对决。保持双方「全随机」或点击任意槽位选宠后，点击上方 <b>开始单局对决</b> 即可查看完整出招与伤害逐回合回放。
              </div>
            )}
          </section>
        </>
      )}

      {tab === "train" && (
        <>
          <section className="card">
            <div style={{ display: "flex", flexWrap: "wrap", justifyContent: "space-between", gap: 10, marginBottom: 12 }}>
              <div>
                <div className="eyebrow">SELF-PLAY PPO TRAINER</div>
                <div style={{ fontSize: 18, fontWeight: 800 }}>自博弈强化学习训练与全随机泛化评测</div>
                <div style={{ fontSize: 12, color: "var(--muted)", marginTop: 2 }}>
                  {meta
                    ? `网络 ${meta.obs_dim}→${meta.hidden}→${meta.hidden}→(${meta.num_actions}+1) · 最近配置: ${meta.matchup_summary || meta.team_mode || "全随机 6v6"} · 更新于 ${meta.updated_at}`
                    : "等待后端报告..."}
                </div>
              </div>

              <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <span className={`pill ${isRunning ? "accent" : "live"}`}>
                  {isRunning
                    ? `训练中 (${meta?.updates_completed ?? 0}/${meta?.total_updates ?? updatesInput})`
                    : "已就绪 / 已完成"}
                </span>
                {meta && !isRunning && meta.protect_champion && (
                  <span className={`pill ${meta.promoted ? "live" : "warn"}`}>
                    {meta.promoted === false
                      ? `🛡️ 保持旧冠军 (旧 ${meta.champion_score_before?.toFixed(3) ?? "-"} > 新 ${meta.best_score.toFixed(3)})`
                      : `🏆 已晋升新冠军 (${meta.best_score.toFixed(3)})`}
                  </span>
                )}
                {meta && (meta.exp_samples ?? 0) > 0 && (
                  <span className="pill accent">
                    已融合 {meta.exp_samples} 步对局经验
                  </span>
                )}
                <button className="btn sm" onClick={() => { fetchReport(); fetchExperience(); fetchCheckpoints(); }}>
                  刷新数据
                </button>
                <button className="btn sm" onClick={() => setTab("arena")}>
                  编辑 P1/P2 配对
                </button>
              </div>
            </div>

            <div style={{ marginBottom: 10 }}>
              <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                训练对局分布模式（推荐保持「全随机 6v6」为主力）：
              </div>
              <div className="mode-pills">
                {TEAM_MODES.map((m) => (
                  <button
                    key={m.id}
                    className={`mode-pill ${teamMode === m.id ? "active" : ""}`}
                    onClick={() => setTeamMode(m.id)}
                    title={m.hint}
                  >
                    {m.label}
                  </button>
                ))}
              </div>
              <div style={{ fontSize: 11, color: "var(--muted)", marginTop: 5 }}>
                {TEAM_MODES.find((m) => m.id === teamMode)?.hint}
                {(teamMode === "custom" || teamMode === "custom_mixed") && ` · 当前自定义槽位: ${matchupSummaryText}`}
              </div>
            </div>

            <div style={{ display: "flex", flexWrap: "wrap", gap: 14, alignItems: "center", padding: "8px 0", borderTop: "1px solid var(--border)", fontSize: 12 }}>
              <label style={{ display: "flex", alignItems: "center", gap: 5, cursor: "pointer", fontWeight: 600 }}>
                <input type="checkbox" checked={resumeTrain} onChange={(e) => setResumeTrain(e.target.checked)} />
                基于现有最优模型续训 (Resume)
              </label>
              <label style={{ display: "flex", alignItems: "center", gap: 5, cursor: "pointer", fontWeight: 600 }}>
                <input type="checkbox" checked={protectChampion} onChange={(e) => setProtectChampion(e.target.checked)} />
                防退化冠军保护（仅超越旧冠军才覆盖）
              </label>
              <label style={{ display: "flex", alignItems: "center", gap: 5, cursor: "pointer", fontWeight: 600 }}>
                <input type="checkbox" checked={useExperience} onChange={(e) => setUseExperience(e.target.checked)} />
                融合单局经验池模仿学习 ({expStats.total_steps} 步可用)
              </label>
              {useExperience && (
                <label style={{ display: "flex", alignItems: "center", gap: 5, color: "var(--muted)" }}>
                  BC 权重:
                  <input
                    className="input"
                    type="number"
                    min={0}
                    max={1}
                    step={0.05}
                    style={{ width: 68 }}
                    value={bcWeightInput}
                    onChange={(e) => setBcWeightInput(Number(e.target.value))}
                  />
                </label>
              )}
            </div>

            <div style={{ display: "flex", flexWrap: "wrap", gap: 10, alignItems: "flex-end", paddingTop: 8, borderTop: "1px solid var(--border)" }}>
              <label style={{ fontSize: 11, color: "var(--muted)", display: "flex", flexDirection: "column", gap: 3 }}>
                训练轮数 (Updates)
                <input
                  className="input"
                  type="number"
                  min={15}
                  max={500}
                  value={updatesInput}
                  onChange={(e) => setUpdatesInput(Number(e.target.value))}
                />
              </label>
              <label style={{ fontSize: 11, color: "var(--muted)", display: "flex", flexDirection: "column", gap: 3 }}>
                并行环境 (Envs)
                <input
                  className="input"
                  type="number"
                  min={4}
                  max={64}
                  value={envsInput}
                  onChange={(e) => setEnvsInput(Number(e.target.value))}
                />
              </label>
              <label style={{ fontSize: 11, color: "var(--muted)", display: "flex", flexDirection: "column", gap: 3 }}>
                学习率 (LR)
                <input
                  className="input"
                  type="number"
                  step={0.0001}
                  value={lrInput}
                  onChange={(e) => setLrInput(Number(e.target.value))}
                />
              </label>
              <label style={{ fontSize: 11, color: "var(--muted)", display: "flex", flexDirection: "column", gap: 3 }}>
                随机种子 (Seed)
                <input
                  className="input"
                  type="number"
                  value={trainSeedInput}
                  onChange={(e) => setTrainSeedInput(Number(e.target.value))}
                />
              </label>

              {!isRunning ? (
                <button className="btn primary" onClick={handleStartTrain}>
                  🚀 开始自博弈训练
                </button>
              ) : (
                <button className="btn danger" onClick={handleStopTrain}>
                  ■ 停止训练
                </button>
              )}
              <button
                className="btn"
                onClick={() => handleDistillMcts(6)}
                disabled={distillLoading || isRunning}
                title="让蒙特卡洛树搜索专家打 6 局全随机对局，把走法存入经验池供后续训练模仿学习"
              >
                {distillLoading ? "MCTS 采样中..." : "⚡ 采集 6 局蒙特卡洛专家样本"}
              </button>
            </div>

            {trainMsg && (
              <div style={{ fontSize: 12, fontWeight: 700, color: "#15803d", marginTop: 8 }}>
                {trainMsg}
              </div>
            )}
            {report?.server?.logs && report.server.logs.length > 0 && (
              <pre className="log-tail">{report.server.logs.slice(-8).join("\n")}</pre>
            )}
          </section>

          {meta && (
            <section className="kpi-grid">
              <div className="card">
                <div style={{ fontSize: 12, color: "var(--muted)" }}>模型产物与模拟吞吐</div>
                <div className="kpi-val" style={{ color: "#1d4ed8" }}>
                  {((meta.param_count ?? 0) / 1000).toFixed(1)}k 参数
                </div>
                <div style={{ fontSize: 11, color: "var(--muted)" }}>
                  ONNX {formatBytes(meta.onnx_bytes ?? 0)} · {(meta.steps_per_sec ?? 0).toFixed(0)} steps/s ·{" "}
                  {((meta.total_env_steps ?? 0) / 1000).toFixed(1)}k 步
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: "var(--muted)" }}>对阵 RandomAgent 胜率</div>
                <div className="kpi-val" style={{ color: "#16a34a" }}>
                  {((latestPt?.vs_random_wr ?? meta.best_vs_random ?? 0) * 100).toFixed(1)}%
                </div>
                <div style={{ fontSize: 11, color: "var(--muted)" }}>
                  峰值 {((meta.best_vs_random ?? 0) * 100).toFixed(1)}% · 最新阶段: {latestPt?.stage ?? "-"}
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: "var(--muted)" }}>对阵 HeuristicAgent 胜率</div>
                <div className="kpi-val" style={{ color: "#b45309" }}>
                  {((meta.best_vs_heuristic ?? 0) * 100).toFixed(1)}%
                </div>
                <div style={{ fontSize: 11, color: "var(--muted)" }}>
                  最新 {((latestPt?.vs_heuristic_wr ?? 0) * 100).toFixed(1)}% · 综合分{" "}
                  {(meta.best_score ?? -1) >= 0 ? meta.best_score.toFixed(3) : "-"}
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: "var(--muted)" }}>图鉴数据覆写规模</div>
                <div className="kpi-val" style={{ color: "#7c3aed" }}>
                  {db?.real_stats_pets ?? "-"} / {db?.total_pets ?? "-"}
                </div>
                <div style={{ fontSize: 11, color: "var(--muted)" }}>
                  真实种族值精灵 · {db?.total_skills ?? "-"} 技能 · {db?.total_learnsets ?? "-"} 可学映射
                </div>
              </div>
            </section>
          )}

          <section className="charts-2">
            <div className="card">
              <div style={{ fontWeight: 800, fontSize: 14, marginBottom: 8 }}>三阶段课程与自博弈胜率曲线</div>
              <WinRateChart history={history} isRunning={isRunning} />
            </div>
            <div className="card">
              <div style={{ fontWeight: 800, fontSize: 14, marginBottom: 8 }}>价值损失 (Value Loss) 与策略熵 (Entropy)</div>
              <LossEntropyChart history={history} isRunning={isRunning} />
            </div>
          </section>

          <section className="card">
            <div style={{ fontWeight: 800, fontSize: 14, marginBottom: 10 }}>
              Rust 竞技场交叉评测排行榜（arena.exe 实测 · {report?.generated_at ?? meta?.updated_at ?? "-"}）
            </div>
            {benchmarks.length === 0 ? (
              <div className="empty-box">暂无竞技场基准数据。</div>
            ) : (
              <table className="arena-table">
                <thead>
                  <tr>
                    <th>P1 (评测方)</th>
                    <th>P2 (对手)</th>
                    <th>模式</th>
                    <th>局数</th>
                    <th style={{ width: 220 }}>P1 胜率</th>
                    <th>平均回合</th>
                    <th>速度 (steps/s)</th>
                  </tr>
                </thead>
                <tbody>
                  {benchmarks.map((row, idx) => (
                    <tr key={idx}>
                      <td><b>{row.p1_name}</b></td>
                      <td>{row.p2_name}</td>
                      <td><span className="pill">{row.mode}</span></td>
                      <td>{row.games}</td>
                      <td>
                        <div className="bar-wrap">
                          <div className="bar-track">
                            <div
                              className="bar-fill"
                              style={{
                                width: `${Math.min(100, row.p1_winrate ?? 0)}%`,
                                background:
                                  (row.p1_winrate ?? 0) >= 70
                                    ? "#16a34a"
                                    : (row.p1_winrate ?? 0) >= 50
                                    ? "#2563eb"
                                    : "#d97706",
                              }}
                            />
                          </div>
                          <span style={{ minWidth: 46, textAlign: "right", fontWeight: 700 }}>
                            {(row.p1_winrate ?? 0).toFixed(1)}%
                          </span>
                        </div>
                      </td>
                      <td>{(row.avg_turns ?? 0).toFixed(1)}</td>
                      <td>{(row.steps_per_sec ?? 0).toFixed(0)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>

          <section className="card">
            <div style={{ fontWeight: 800, fontSize: 14, marginBottom: 10 }}>自动录制 6v6 战报逐回合回放</div>
            <TraceReplayViewer traces={traces} />
          </section>

          <section className="lineup-grid-2">
            <div className="card">
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, marginBottom: 10, flexWrap: "wrap" }}>
                <div>
                  <div style={{ fontWeight: 800, fontSize: 14 }}>模拟经验池 (Behavior Cloning + Value)</div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>
                    累计 {expStats.total_matches} 局 · {expStats.total_steps} 决策步（胜方示范 {expStats.winner_steps} 步）· {formatBytes(expStats.file_bytes)}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6 }}>
                  <button className="btn sm primary" onClick={() => handleDistillMcts(6)} disabled={distillLoading}>
                    {distillLoading ? "MCTS 采样中..." : "⚡ 采集 6 局蒙特卡洛专家样本"}
                  </button>
                  <button className="btn sm" onClick={handleClearExperience} disabled={expStats.total_steps === 0}>
                    清空
                  </button>
                </div>
              </div>
              {expStats.recent_matches.length === 0 ? (
                <div className="empty-box">
                  暂无沉淀经验。在「对战引擎」打单局会自动录制，或点右上角快速采集 MCTS 高手对局。
                </div>
              ) : (
                <div style={{ display: "flex", flexDirection: "column", gap: 6, maxHeight: 210, overflowY: "auto" }}>
                  {expStats.recent_matches.map((m, idx) => (
                    <div
                      key={idx}
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "center",
                        gap: 8,
                        fontSize: 11,
                        padding: "6px 8px",
                        borderRadius: 8,
                        background: "var(--card-soft)",
                        border: "1px solid var(--border)",
                      }}
                    >
                      <span>
                        <b>{m.source}</b> · {m.matchup}
                      </span>
                      <span className="pill">
                        {m.winner} · +{m.steps_added} 步
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="card">
              <div style={{ fontWeight: 800, fontSize: 14, marginBottom: 8 }}>
                当前正式冠军与历史快照归档（防退化回滚）
              </div>
              {checkpoints.champion ? (
                <div
                  style={{
                    padding: "8px 10px",
                    borderRadius: 10,
                    background: "#dcfce7",
                    border: "1px solid #86efac",
                    fontSize: 12,
                    marginBottom: 8,
                  }}
                >
                  <b>🏆 正式冠军 ({checkpoints.champion.filename})</b> · 更新于 {checkpoints.champion.updated_at} · 综合分{" "}
                  {String((checkpoints.champion.metadata?.best_combo_score as number | undefined) ?? "-")}
                </div>
              ) : (
                <div className="empty-box">尚未生成正式冠军模型。</div>
              )}
              <div style={{ display: "flex", flexDirection: "column", gap: 5, maxHeight: 165, overflowY: "auto" }}>
                {checkpoints.checkpoints.map((ck) => (
                  <div
                    key={ck.filename}
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      fontSize: 11,
                      padding: "5px 8px",
                      borderRadius: 8,
                      background: "var(--card-soft)",
                      border: "1px solid var(--border)",
                    }}
                  >
                    <span>{ck.filename}</span>
                    <span style={{ color: "var(--muted)" }}>
                      {ck.updated_at} · vsHeur{" "}
                      {typeof ck.metadata?.best_vs_heuristic === "number"
                        ? `${(ck.metadata.best_vs_heuristic * 100).toFixed(1)}%`
                        : "-"}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </section>
        </>
      )}

      {tab === "warehouse" && (
        <section className="card">
          <div style={{ display: "flex", flexWrap: "wrap", justifyContent: "space-between", alignItems: "center", gap: 10, marginBottom: 12 }}>
            <div>
              <div className="eyebrow">LINEUP WAREHOUSE</div>
              <div style={{ fontSize: 18, fontWeight: 800 }}>配置仓库 · 常用体系保存与一键导入</div>
            </div>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
              <input
                className="input"
                placeholder="输入新预设名称..."
                value={presetNameInput}
                onChange={(e) => setPresetNameInput(e.target.value)}
              />
              <button className="btn sm" onClick={() => saveSideAsPreset("P1", presetNameInput)}>
                保存 P1 阵容
              </button>
              <button className="btn sm" onClick={() => saveSideAsPreset("P2", presetNameInput)}>
                保存 P2 阵容
              </button>
            </div>
          </div>

          {warehouseMsg && (
            <div style={{ fontSize: 12, fontWeight: 700, color: "#15803d", marginBottom: 10 }}>
              {warehouseMsg}
            </div>
          )}

          <div className="lineup-grid-2">
            {catalog.presets.map((preset) => (
              <div
                key={preset.id}
                style={{
                  border: "1px solid var(--border)",
                  borderRadius: 12,
                  padding: 12,
                  background: "var(--card-soft)",
                  display: "flex",
                  flexDirection: "column",
                  gap: 8,
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
                  <div>
                    <b>{preset.name}</b>{" "}
                    <span className="pill">{preset.magic || "魔力强化"}</span>
                  </div>
                  <div style={{ display: "flex", gap: 6 }}>
                    <button
                      className="btn sm"
                      onClick={() => {
                        importPresetToSide("P1", preset.id);
                        setTab("arena");
                      }}
                    >
                      载入 P1
                    </button>
                    <button
                      className="btn sm"
                      onClick={() => {
                        importPresetToSide("P2", preset.id);
                        setTab("arena");
                      }}
                    >
                      载入 P2
                    </button>
                    {!preset.builtin && (
                      <button className="btn sm danger" onClick={() => deletePreset(preset.id)}>
                        删
                      </button>
                    )}
                  </div>
                </div>
                <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                  {preset.team.map((s, i) => (
                    <span key={i} className="pill">
                      {s.pet_name}({s.nature})
                    </span>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </section>
      )}

      {pickerState && (
        <PetPickerModal
          catalog={catalog}
          sideLabel={pickerState.side}
          slotIndex={pickerState.slot}
          initialSlot={
            pickerState.side === "P1"
              ? p1Team[pickerState.slot] ?? null
              : p2Team[pickerState.slot] ?? null
          }
          onClose={() => setPickerState(null)}
          onConfirm={(spec) => {
            if (pickerState.side === "P1") {
              setP1Random(false);
              setP1Team((prev) => {
                const next = [...prev];
                if (pickerState.slot < next.length) {
                  next[pickerState.slot] = spec;
                } else {
                  next.push(spec);
                }
                return next.slice(0, 6);
              });
            } else {
              setP2Random(false);
              setP2Team((prev) => {
                const next = [...prev];
                if (pickerState.slot < next.length) {
                  next[pickerState.slot] = spec;
                } else {
                  next.push(spec);
                }
                return next.slice(0, 6);
              });
            }
            if (teamMode === "random") setTeamMode("custom_mixed");
            setPickerState(null);
          }}
        />
      )}
    </div>
  );
}

export function App() {
  return (
    <StudioErrorBoundary>
      <StudioInner />
    </StudioErrorBoundary>
  );
}

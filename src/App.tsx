import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AbilityData,
  AnalysisPayload,
  HudStatusPayload,
  MarkData,
  MetaTeamPreset,
  PetData,
  ReplaySummary,
  SkillData,
  UserTeamConfig,
} from "./types";

interface KnowledgeSummary {
  types: string[];
  type_chart: Record<string, Record<string, number>>;
  pets: PetData[];
  pet_names: string[];
  pet_count: number;
  skill_count: number;
  ability_count: number;
  mark_count: number;
  abilities: AbilityData[];
  marks: MarkData[];
}

interface DexSearchResult {
  pets: PetData[];
  skills: SkillData[];
}

interface PetDetailResult {
  pet: PetData;
  learnset: SkillData[];
  meta_sets: Array<{ set_name: string; popularity: number; skills: string[]; threat_note: string }>;
}

const NATURES = [
  "未知/随机",
  "胆小（+速度 -物攻）",
  "爽朗（+速度 -魔攻）",
  "急躁（+速度 -物防）",
  "天真（+速度 -魔防）",
  "保守（+魔攻 -物攻）",
  "稳重（+魔攻 -物防）",
  "马虎（+魔攻 -魔防）",
  "冷静（+魔攻 -速度）",
  "固执（+物攻 -魔攻）",
  "孤僻（+物攻 -物防）",
  "调皮（+物攻 -魔防）",
  "勇敢（+物攻 -速度）",
  "大胆（+物防 -物攻）",
  "淘气（+物防 -魔攻）",
  "无虑（+物防 -魔防）",
  "悠闲（+物防 -速度）",
  "温和（+魔防 -物攻）",
  "沉着（+魔防 -物攻）",
  "温顺（+魔防 -物防）",
  "慎重（+魔防 -魔攻）",
  "狂妄（+魔防 -速度）",
  "平衡",
];

interface PetComboboxProps {
  value: string;
  options: string[];
  onChange: (val: string) => void;
  placeholder?: string;
}

function PetCombobox({ value, options, onChange, placeholder }: PetComboboxProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    function handleOutsideClick(e: MouseEvent) {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
        setQuery("");
      }
    }
    document.addEventListener("mousedown", handleOutsideClick);
    return () => document.removeEventListener("mousedown", handleOutsideClick);
  }, []);

  const { visible, totalMatched } = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      return { visible: options.slice(0, 80), totalMatched: options.length };
    }
    const prefixMatches: string[] = [];
    const subMatches: string[] = [];
    for (const name of options) {
      const low = name.toLowerCase();
      if (low.startsWith(q)) {
        prefixMatches.push(name);
      } else if (low.includes(q)) {
        subMatches.push(name);
      }
    }
    const all = [...prefixMatches, ...subMatches];
    return { visible: all.slice(0, 80), totalMatched: all.length };
  }, [options, query]);

  function selectOption(name: string) {
    onChange(name);
    setOpen(false);
    setQuery("");
  }

  return (
    <div className="pet-combobox" ref={containerRef}>
      <div className="pet-combobox-input-wrap">
        <input
          ref={inputRef}
          className="input"
          value={open ? query : value}
          onFocus={() => {
            setQuery("");
            setOpen(true);
          }}
          onClick={() => {
            if (!open) {
              setQuery("");
              setOpen(true);
            }
          }}
          onChange={(e) => {
            setQuery(e.target.value);
            if (!open) setOpen(true);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && visible.length > 0) {
              e.preventDefault();
              selectOption(visible[0]);
            } else if (e.key === "Escape") {
              setOpen(false);
              setQuery("");
              inputRef.current?.blur();
            }
          }}
          placeholder={open ? (value ? `当前: ${value}，输入关键词过滤...` : placeholder) : placeholder}
        />
        <div className="pet-combobox-actions">
          {(query || value) && (
            <button
              type="button"
              className="pet-combobox-btn"
              title="清空搜索"
              onMouseDown={(e) => {
                e.preventDefault();
                setQuery("");
                setOpen(true);
                inputRef.current?.focus();
              }}
            >
              ×
            </button>
          )}
          <button
            type="button"
            className="pet-combobox-btn"
            title="展开/收起列表"
            onMouseDown={(e) => {
              e.preventDefault();
              if (open) {
                setOpen(false);
                setQuery("");
              } else {
                setQuery("");
                setOpen(true);
                inputRef.current?.focus();
              }
            }}
          >
            ▾
          </button>
        </div>
      </div>

      {open && (
        <div className="pet-combobox-menu">
          {visible.length === 0 ? (
            <div className="pet-combobox-empty">未找到匹配精灵</div>
          ) : (
            <>
              {visible.map((name) => (
                <div
                  key={name}
                  className={`pet-combobox-item ${name === value ? "active" : ""}`}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    selectOption(name);
                  }}
                >
                  <span>{name}</span>
                  {name === value && <span style={{ fontSize: 11 }}>当前</span>}
                </div>
              ))}
              {totalMatched > 80 && (
                <div className="pet-combobox-hint">
                  共 {totalMatched} 只匹配（显示前 80 只，继续输入可精确筛选）
                </div>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
}

const IV_KEYS: Array<{ key: string; label: string }> = [
  { key: "hp", label: "生命" },
  { key: "atk", label: "物攻" },
  { key: "matk", label: "魔攻" },
  { key: "def", label: "物防" },
  { key: "mdef", label: "魔防" },
  { key: "spd", label: "速度" },
];

const SCENE_LABELS: Record<string, string> = {
  Overworld: "非战斗/大厅（HUD 自动隐藏）",
  LeadSelection: "选首发阶段（自动读取我方 6 宠）",
  BattleTurnReady: "战斗选招回合（显示全量建议）",
  BattleAnimation: "出招动画/弹窗/播报期（自动记牌中）",
  SwitchMenu: "换宠菜单（显示存活联防排行）",
  ForcedSwitch: "我方阵亡强制换宠（优先显示存活替补）",
  EnemyFainted: "敌方当前精灵已阵亡（等待对方派宠）",
};

export function App() {
  const [tab, setTab] = useState<"battle" | "team" | "dex">("battle");
  const [teamSubTab, setTeamSubTab] = useState<"live" | "preset" | "meta">("live");
  const [payload, setPayload] = useState<AnalysisPayload | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string>("");
  const [liveActive, setLiveActive] = useState(false);
  const [hudVisible, setHudVisible] = useState(false);
  const [windowFound, setWindowFound] = useState<string>("未检测");
  const [observedInput, setObservedInput] = useState("");
  const [imagePathInput, setImagePathInput] = useState("");
  const [knowledge, setKnowledge] = useState<KnowledgeSummary | null>(null);
  const [userTeam, setUserTeam] = useState<UserTeamConfig | null>(null);
  const [metaTeams, setMetaTeams] = useState<MetaTeamPreset[]>([]);
  const [teamSaveMsg, setTeamSaveMsg] = useState("");

  const [dexQuery, setDexQuery] = useState("");
  const [dexResults, setDexResults] = useState<DexSearchResult>({ pets: [], skills: [] });
  const [selectedPet, setSelectedPet] = useState<PetDetailResult | null>(null);

  const [starfallStacks, setStarfallStacks] = useState(5);
  const [starfallDmg, setStarfallDmg] = useState(121);
  const [replayList, setReplayList] = useState<ReplaySummary[]>([]);
  const [replayMsg, setReplayMsg] = useState("");
  const [errorMsg, setErrorMsg] = useState("");

  useEffect(() => {
    invoke<KnowledgeSummary>("get_knowledge_summary")
      .then((res) => {
        setKnowledge(res);
        setDexResults({ pets: res.pets, skills: [] });
      })
      .catch((e) => setErrorMsg(String(e)));

    invoke<UserTeamConfig>("get_user_team")
      .then(setUserTeam)
      .catch(() => {});

    invoke<MetaTeamPreset[]>("get_meta_teams")
      .then(setMetaTeams)
      .catch(() => {});

    refreshWindowStatus();
    refreshReplays();

    const unlisten = listen<AnalysisPayload>("battle-update", (ev) => {
      setPayload(ev.payload);
      if (ev.payload.is_random_team_mode) {
        setTeamSubTab("live");
      }
    });
    const unlistenStatus = listen<HudStatusPayload>("hud-status", (ev) => {
      setLiveActive(ev.payload.active);
      setWindowFound(
        ev.payload.window_found
          ? `已检测到游戏: ${ev.payload.window_title} (${ev.payload.width}x${ev.payload.height})`
          : "未找到游戏窗口（将回退主屏）"
      );
    });
    return () => {
      unlisten.then((fn) => fn());
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  async function refreshWindowStatus() {
    try {
      const info = await invoke<{
        found: boolean;
        title?: string;
        width?: number;
        height?: number;
      }>("detect_game_window");
      setWindowFound(
        info.found
          ? `已检测到游戏: ${info.title || "游戏窗口"} (${info.width}x${info.height})`
          : "未找到游戏窗口（将回退主屏）"
      );
    } catch {
      setWindowFound("仅桌面模式可用");
    }
  }

  function parseObserved(): string[] {
    return observedInput
      .replace(/，/g, ",")
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
  }

  async function handleAnalyzeSample() {
    setErrorMsg("");
    try {
      const url = await invoke<string>("get_sample_image_data_url");
      setPreviewUrl(url);
      const res = await invoke<AnalysisPayload>("analyze_sample_image", {
        observedSkills: parseObserved(),
      });
      setPayload(res);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleAnalyzeFile() {
    if (!imagePathInput.trim()) return;
    setErrorMsg("");
    try {
      const res = await invoke<AnalysisPayload>("analyze_image_file", {
        path: imagePathInput.trim(),
        observedSkills: parseObserved(),
      });
      setPayload(res);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleStartStopAssistant() {
    setErrorMsg("");
    try {
      if (liveActive) {
        const st = await invoke<HudStatusPayload>("stop_assistant");
        setLiveActive(false);
        setHudVisible(false);
        setWindowFound(
          st.window_found
            ? `已检测到游戏: ${st.window_title} (${st.width}x${st.height})`
            : "未找到游戏窗口（将回退主屏）"
        );
      } else {
        setPreviewUrl("");
        const st = await invoke<HudStatusPayload>("start_assistant", {
          intervalMs: 180,
          observedSkills: parseObserved(),
        });
        setLiveActive(true);
        setHudVisible(true);
        setWindowFound(
          st.window_found
            ? `已检测到游戏: ${st.window_title} (${st.width}x${st.height})`
            : "未找到游戏窗口（将回退主屏）"
        );
      }
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleToggleHud() {
    setErrorMsg("");
    try {
      const next = !hudVisible;
      await invoke("set_hud_visible", { visible: next });
      setHudVisible(next);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleApplyObserved() {
    try {
      const res = await invoke<AnalysisPayload | null>("set_observed_enemy_skills", {
        skills: parseObserved(),
      });
      if (res) setPayload(res);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function refreshReplays() {
    try {
      const list = await invoke<ReplaySummary[]>("list_match_replays");
      setReplayList(list);
    } catch {
      // ignore in browser preview mode
    }
  }

  async function handleSaveReplay(outcome = "undecided") {
    setErrorMsg("");
    setReplayMsg("");
    try {
      const savedPath = await invoke<string>("save_match_replay", { outcome });
      setReplayMsg(`已保存战报至: ${savedPath}`);
      await refreshReplays();
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleResetMatchMemory() {
    setErrorMsg("");
    setObservedInput("");
    setReplayMsg("");
    try {
      const res = await invoke<AnalysisPayload | null>("reset_match_memory");
      if (res) setPayload(res);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleSaveTeam() {
    if (!userTeam) return;
    setTeamSaveMsg("");
    try {
      const updated = await invoke<AnalysisPayload | null>("save_user_team", {
        teamCfg: userTeam,
      });
      if (updated) setPayload(updated);
      setTeamSaveMsg("已保存至 data/user_team.json 并重新计算对局建议");
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  function updateTeamSlot(idx: number, patch: Partial<UserTeamConfig["slots"][number]>) {
    if (!userTeam) return;
    const nextSlots = userTeam.slots.map((s, i) => (i === idx ? { ...s, ...patch } : s));
    setUserTeam({ ...userTeam, slots: nextSlots });
  }

  function toggleSlotIv(idx: number, statKey: string) {
    if (!userTeam) return;
    const cur = userTeam.slots[idx].ivs;
    if (cur.includes(statKey)) {
      updateTeamSlot(idx, { ivs: cur.filter((k) => k !== statKey) });
    } else if (cur.length < 3) {
      updateTeamSlot(idx, { ivs: [...cur, statKey] });
    }
  }

  async function handleUpdateLiveSlot(
    petName: string,
    nature: string,
    ivs: string[],
    bloodline: string
  ) {
    setErrorMsg("");
    try {
      const updated = await invoke<AnalysisPayload | null>("update_live_team_slot", {
        petName,
        nature,
        ivs,
        bloodline,
      });
      if (updated) setPayload(updated);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleApplyLiveToPreset() {
    setTeamSaveMsg("");
    setErrorMsg("");
    try {
      const saved = await invoke<UserTeamConfig>("apply_live_team_to_preset");
      setUserTeam(saved);
      setTeamSaveMsg("已将本局自动识队阵容存入固定队预设");
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleToggleFainted(side: "self" | "enemy", petName: string) {
    setErrorMsg("");
    try {
      const updated = await invoke<AnalysisPayload | null>("toggle_pet_fainted", {
        side,
        petName,
      });
      if (updated) setPayload(updated);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleApplyMetaTeam(preset: MetaTeamPreset) {
    setErrorMsg("");
    setTeamSaveMsg("");
    const nextTeam: UserTeamConfig = {
      team_name: preset.name,
      slots: preset.slots.map((s) => ({
        pet_name: s.pet_name,
        nature: s.nature,
        ivs: s.ivs.slice(0, 3),
        skills: s.skills.slice(0, 4),
        bloodline: s.bloodline || "",
        is_boss_form: false,
      })),
    };
    try {
      const updated = await invoke<AnalysisPayload | null>("save_user_team", {
        teamCfg: nextTeam,
      });
      setUserTeam(nextTeam);
      if (updated) setPayload(updated);
      setTeamSubTab("preset");
      setTeamSaveMsg(`已将「${preset.name}」一键导入为我的固定队预设（data/user_team.json）`);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleDexSearch(q: string) {
    setDexQuery(q);
    try {
      const res = await invoke<DexSearchResult>("search_dex", { query: q, limit: 40 });
      setDexResults(res);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleSelectPet(petName: string) {
    try {
      const detail = await invoke<PetDetailResult>("get_pet_detail", { petName });
      setSelectedPet(detail);
    } catch (e) {
      setErrorMsg(String(e));
    }
  }

  async function handleStarfallChange(n: number) {
    setStarfallStacks(n);
    try {
      const dmg = await invoke<number>("calc_starfall_damage", { stacks: n });
      setStarfallDmg(dmg);
    } catch {
      setStarfallDmg(n <= 0 ? 0 : n * n + 24 * n - 24);
    }
  }

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div>
          <div className="brand">Better Roco PVP</div>
          <div className="brand-sub">
            v0.8 ·{" "}
            {knowledge
              ? `${knowledge.pet_count} 精灵 · ${knowledge.skill_count} 技能`
              : "加载中"}
          </div>
        </div>

        <div className="card">
          <div className="card-title">BetterGI 式启动控制</div>
          <div style={{ fontSize: 12, color: "#94a3b8", marginBottom: 8 }}>{windowFound}</div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <button
              className={`btn ${liveActive ? "danger" : ""}`}
              style={{ padding: "11px 12px", fontSize: 13 }}
              onClick={handleStartStopAssistant}
            >
              {liveActive ? "⏹ 停止实时辅助" : "▶ 一键启动实时辅助（抓窗 + 透明 HUD）"}
            </button>
            <button
              className={`btn ${hudVisible ? "active-good" : "secondary"}`}
              onClick={handleToggleHud}
            >
              {hudVisible ? "隐藏透明指示框 HUD" : "单独显示透明指示框 HUD"}
            </button>
            <button className="btn secondary" onClick={refreshWindowStatus}>
              重新扫描游戏窗口
            </button>
            <button
              className="btn secondary"
              style={{ fontSize: 11, color: "#94a3b8", padding: "6px 10px" }}
              onClick={handleAnalyzeSample}
            >
              测试静态示例图 (鸭吉吉)
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-title">敌方已暴露技能补录</div>
          <input
            className="input"
            value={observedInput}
            onChange={(e) => setObservedInput(e.target.value)}
            placeholder="例如: 音波弹, 快速移动"
          />
          <button
            className="btn secondary"
            style={{ width: "100%", marginTop: 8 }}
            onClick={handleApplyObserved}
          >
            应用并重算敌方配招
          </button>
          <button
            className="btn secondary"
            style={{ width: "100%", marginTop: 6 }}
            onClick={handleResetMatchMemory}
          >
            重置本局自动记牌
          </button>
        </div>

        <div className="card">
          <div className="card-title">分析本地截图</div>
          <input
            className="input"
            value={imagePathInput}
            onChange={(e) => setImagePathInput(e.target.value)}
            placeholder="输入完整图片路径..."
          />
          <button
            className="btn secondary"
            style={{ width: "100%", marginTop: 8 }}
            onClick={handleAnalyzeFile}
          >
            解析该图片
          </button>
        </div>

        {errorMsg && (
          <div className="card" style={{ borderColor: "#ef4444", color: "#fca5a5", fontSize: 12 }}>
            {errorMsg}
          </div>
        )}
      </aside>

      <main className="main-area">
        <div className="tabs">
          <button
            className={`tab-btn ${tab === "battle" ? "active" : ""}`}
            onClick={() => setTab("battle")}
          >
            战术总览 &amp; 叠层预览
          </button>
          <button
            className={`tab-btn ${tab === "team" ? "active" : ""}`}
            onClick={() => setTab("team")}
          >
            我的 6 宠队伍
          </button>
          <button
            className={`tab-btn ${tab === "dex" ? "active" : ""}`}
            onClick={() => setTab("dex")}
          >
            全量图鉴 &amp; 星陨公式
          </button>
        </div>

        {tab === "battle" && (
          <>
            <div className="card">
              <div className="card-title" style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <span>
                  {liveActive
                    ? "🟢 实时视觉辅助运行中 · 透明指示框已贴合游戏客户区"
                    : "BetterGI 式游戏透明指示框"}
                </span>
                {payload && (
                  <span style={{ color: "#94a3b8", fontWeight: 400, fontSize: 12 }}>
                    {SCENE_LABELS[payload.state.scene] ?? payload.state.scene} · 耗时 {payload.latency_ms} ms
                  </span>
                )}
              </div>
              {previewUrl ? (
                <div className="preview-stage">
                  <img src={previewUrl} alt="PVP 画面预览" />
                  {payload?.hud_badges.map((b) => (
                    <div
                      key={b.id}
                      className={`hud-badge ${b.kind} ${b.accent}`}
                      style={{ left: `${b.x * 100}%`, top: `${b.y * 100}%` }}
                    >
                      <div className="hud-badge-title">{b.title}</div>
                      <div className="hud-badge-detail">{b.detail}</div>
                    </div>
                  ))}
                </div>
              ) : (
                <div
                  style={{
                    background: "#0d121d",
                    border: "1px dashed #334155",
                    borderRadius: 10,
                    padding: "16px 18px",
                    fontSize: 13,
                    lineHeight: 1.8,
                    color: "#cbd5e1",
                  }}
                >
                  <div>
                    <b style={{ color: "#7dd3fc" }}>① 保持《洛克王国：世界》为窗口化 / 无边框窗口</b>（不要最小化）
                  </div>
                  <div>
                    <b style={{ color: "#7dd3fc" }}>② 点击左侧「▶ 一键启动实时辅助」</b>：游戏画面四角会出现蓝色透明锁定框 + 顶部状态栏（纯鼠标穿透，不影响点击游戏）
                  </div>
                  <div>
                    <b style={{ color: "#7dd3fc" }}>③ 进局选首发 / 对战回合</b>：自动识别 6 宠、技能卡、敌方防御 CD，并在游戏右上角透明浮窗实时显示胜率、斩杀线与出招建议
                  </div>
                </div>
              )}
            </div>

            {payload && (
              <>
                <div className="grid-2">
                  <div className="card">
                    <div className="card-title">对局态势识别</div>
                    <div style={{ fontSize: 13, lineHeight: 1.7 }}>
                      <div>
                        <b>我方：</b>
                        {payload.advice.self_name} ({payload.advice.self_types.join("/")}) Lv.
                        {payload.state.self_unit.level} · HP{" "}
                        {payload.state.self_unit.hp_current ?? "?"}/
                        {payload.state.self_unit.hp_max ?? "?"} · 能量 ★
                        {payload.state.self_unit.energy ?? "?"} · 剩余{" "}
                        {Math.max(0, 6 - (payload.state.self_fainted_count ?? 0))}/6
                      </div>
                      <div>
                        <b>敌方：</b>
                        {payload.advice.enemy_name} ({payload.advice.enemy_types.join("/")}) Lv.
                        {payload.state.enemy_unit.level} · HP{" "}
                        {payload.state.enemy_unit.hp_percent ?? "?"}% · 能量 ★
                        {payload.state.enemy_unit.energy ?? "?"} · 剩余{" "}
                        {Math.max(0, 6 - (payload.state.enemy_fainted_count ?? 0))}/6
                        {payload.state.enemy_defense_on_cd && (
                          <span className="pill best" style={{ marginLeft: 8 }}>
                            敌方防御CD空窗
                          </span>
                        )}
                      </div>
                      <div>
                        <b>速度线：</b>
                        {payload.advice.speed_comparison}
                        {payload.state.self_exact_speed && (
                          <span className="pill best" style={{ marginLeft: 8 }}>
                            ⚡ 实测速 {payload.state.self_exact_speed}
                          </span>
                        )}
                      </div>
                      {payload.advice.kill_line && (
                        <div style={{ marginTop: 4, fontSize: 12, color: "#f8fafc" }}>
                          <b>逆向斩杀线：</b>
                          秒敌需物攻显示威力 ≥{" "}
                          <span className="pill best">
                            {payload.advice.kill_line.enemy_phys_power_needed}
                          </span>{" "}
                          / 魔攻 ≥{" "}
                          <span className="pill best">
                            {payload.advice.kill_line.enemy_magic_power_needed}
                          </span>
                        </div>
                      )}
                      {payload.advice.wish_impact && (
                        <div style={{ marginTop: 4, fontSize: 12, color: "#e2e8f0" }}>
                          <b>愿力冲击（{payload.advice.wish_impact.bloodline}·{payload.advice.wish_impact.category}·{payload.advice.wish_impact.type_mult}x）：</b>
                          常规 {payload.advice.wish_impact.base_min_pct}~{payload.advice.wish_impact.base_max_pct}%{" "}
                          | 应对状态(2.5x){" "}
                          <span className={payload.advice.wish_impact.counter_can_ko ? "pill best" : ""}>
                            {payload.advice.wish_impact.counter_min_pct}~{payload.advice.wish_impact.counter_max_pct}%
                            {payload.advice.wish_impact.counter_can_ko ? " 可斩杀!" : ""}
                          </span>
                        </div>
                      )}
                      {payload.advice.matchup_notes.map((n, i) => (
                        <div key={i} style={{ color: "#93c5fd" }}>
                          • {n}
                        </div>
                      ))}
                      {payload.advice.tactical_notes &&
                        payload.advice.tactical_notes.map((n, i) => (
                          <div key={`t_${i}`} style={{ color: "#fbbf24" }}>
                            ★ {n}
                          </div>
                        ))}
                    </div>
                  </div>

                  <div className="card">
                    <div className="card-title">敌方主流配招与防反预警</div>
                    {payload.advice.inferred_sets.map((s, i) => (
                      <div key={i} style={{ fontSize: 12, marginBottom: 8 }}>
                        <span className="pill best">{(s.probability * 100).toFixed(0)}%</span>{" "}
                        <b>{s.set_name}</b>
                        <div style={{ color: "#94a3b8", marginTop: 2 }}>
                          未暴露：{s.unrevealed_skills.join("、") || "已全部暴露"}
                        </div>
                        <div style={{ color: "#fbbf24" }}>{s.threat_note}</div>
                      </div>
                    ))}
                    {payload.advice.enemy_top_threats.map((t, i) => (
                      <div key={i} style={{ fontSize: 12, color: "#cbd5e1" }}>
                        • {t.skill} (★{t.cost}, {t.type_mult}x): {t.min_dmg}~{t.max_dmg} (
                        {t.min_pct}~{t.max_pct}%)
                      </div>
                    ))}
                    {payload.advice.enemy_counter_pool &&
                      payload.advice.enemy_counter_pool.length > 0 && (
                        <div style={{ marginTop: 8, paddingTop: 6, borderTop: "1px solid #222a3a" }}>
                          <div style={{ fontSize: 11, color: "#94a3b8", marginBottom: 4 }}>
                            可学防御/应对技能池（防反/打断预警）：
                          </div>
                          <div style={{ display: "flex", flexWrap: "wrap", gap: 4 }}>
                            {payload.advice.enemy_counter_pool.map((c) => (
                              <span
                                key={c.name}
                                className={`pill ${c.is_observed ? "best" : ""}`}
                                title={c.effect_summary}
                              >
                                {c.is_observed ? "✓ " : ""}
                                {c.name}(★{c.cost} {c.category})
                              </span>
                            ))}
                          </div>
                        </div>
                      )}
                  </div>
                </div>

                {payload.advice.sim_advice && (
                  <div className="card">
                    <div
                      className="card-title"
                      style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                    >
                      <span>
                        roco-sim 模拟胜率推演 · {payload.advice.sim_advice.engine_label}
                      </span>
                      <span
                        className={`pill ${payload.advice.sim_advice.winrate_pct >= 50 ? "best" : ""}`}
                        style={{ fontSize: 12 }}
                      >
                        预计胜率 {payload.advice.sim_advice.winrate_pct}%
                      </span>
                    </div>
                    <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 8 }}>
                      {payload.advice.sim_advice.top_actions.map((act, i) => (
                        <div
                          key={i}
                          style={{
                            background: "#121722",
                            border: i === 0 ? "1px solid rgba(34,197,94,0.5)" : "1px solid #222a3a",
                            borderRadius: 8,
                            padding: "6px 10px",
                            fontSize: 12,
                          }}
                        >
                          <div style={{ fontWeight: 700, color: i === 0 ? "#4ade80" : "#e2e8f0" }}>
                            #{i + 1} {act.label}
                          </div>
                          <div style={{ color: "#94a3b8", fontSize: 11, marginTop: 2 }}>
                            搜索占比 {act.visit_pct}% · 胜率 {act.winrate_pct}%
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                <div className="card">
                  <div
                    className="card-title"
                    style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}
                  >
                    <span>
                      自动记牌与结构化战报录制（已归档 {replayList.length} 场）
                    </span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className="btn secondary"
                        style={{ padding: "4px 10px", fontSize: 12 }}
                        onClick={() => handleSaveReplay("win")}
                      >
                        保存战报(胜)
                      </button>
                      <button
                        className="btn secondary"
                        style={{ padding: "4px 10px", fontSize: 12 }}
                        onClick={() => handleSaveReplay("loss")}
                      >
                        保存战报(负)
                      </button>
                      <button
                        className="btn secondary"
                        style={{ padding: "4px 10px", fontSize: 12 }}
                        onClick={() => handleSaveReplay("undecided")}
                      >
                        保存结构化战报
                      </button>
                    </div>
                  </div>
                  {replayMsg && (
                    <div style={{ fontSize: 12, color: "#4ade80", marginBottom: 6 }}>
                      {replayMsg}
                    </div>
                  )}
                  <div style={{ fontSize: 12, color: "#cbd5e1", marginBottom: 6 }}>
                    <b>已揭露敌方精灵（点击可切换阵亡）：</b>
                    {payload.state.enemy_revealed_pets.length === 0 ? (
                      "暂无"
                    ) : (
                      <span style={{ display: "inline-flex", gap: 4, flexWrap: "wrap", verticalAlign: "middle" }}>
                        {payload.state.enemy_revealed_pets.map((ep) => {
                          const dead = (payload.state.enemy_fainted_pets ?? []).includes(ep);
                          return (
                            <button
                              key={ep}
                              type="button"
                              className="pill"
                              style={{
                                border: dead ? "1px solid #ef4444" : "1px solid #334155",
                                background: dead ? "rgba(239,68,68,0.18)" : undefined,
                                color: dead ? "#fca5a5" : undefined,
                                cursor: "pointer",
                              }}
                              onClick={() => handleToggleFainted("enemy", ep)}
                              title="点击切换该敌方精灵阵亡/存活状态"
                            >
                              {dead ? `💀 ${ep}` : ep}
                            </button>
                          );
                        })}
                      </span>
                    )}{" "}
                    &nbsp;|&nbsp; <b>当前敌方已暴露技能：</b>
                    {payload.state.enemy_observed_skills.join("、") || "暂无"}
                    {payload.state.auto_team_pets.length > 0 && (
                      <>
                        {" "}
                        &nbsp;|&nbsp; <b>选首发自动识别我方阵容：</b>
                        {payload.state.auto_team_pets.join(" / ")}
                      </>
                    )}
                  </div>
                  {payload.recent_events.length === 0 ? (
                    <div style={{ fontSize: 12, color: "#64748b" }}>
                      暂无播报记录（开启实时识别后会自动捕捉双方出招与召唤换宠）
                    </div>
                  ) : (
                    payload.recent_events.map((ev, i) => (
                      <div key={i} style={{ fontSize: 12, color: "#93c5fd", padding: "2px 0" }}>
                        [{ev.timestamp}] {ev.side === "enemy" ? "敌方" : "我方"} · {ev.raw_text}
                      </div>
                    ))
                  )}
                </div>

                <div className="grid-2">
                  <div className="card">
                    <div className="card-title">动作推荐排序：{payload.advice.summary}</div>
                    {payload.advice.skill_evaluations.map((ev, idx) => (
                      <div className="skill-row" key={ev.slot}>
                        <div>
                          <b>
                            #{idx + 1} [按键 {ev.slot}] {ev.name}
                          </b>{" "}
                          <span className="pill">
                            {ev.skill_type} · {ev.category} · ★{ev.cost}
                          </span>
                          {ev.live_power && (
                            <span className="pill" style={{ marginLeft: 4 }}>
                              面板威力 {ev.live_power}
                            </span>
                          )}
                          <div style={{ fontSize: 12, color: "#94a3b8", marginTop: 3 }}>
                            {ev.reason}
                          </div>
                        </div>
                        <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", gap: 4 }}>
                          <span className={`pill ${idx === 0 ? "best" : ""}`}>评分 {ev.score}</span>
                          {ev.expected_ev != null && ev.worst_case_score != null && (
                            <span style={{ fontSize: 11, color: "#94a3b8" }}>
                              EV {ev.expected_ev > 0 ? `+${ev.expected_ev}` : ev.expected_ev} / 保底{" "}
                              {ev.worst_case_score > 0
                                ? `+${ev.worst_case_score}`
                                : ev.worst_case_score}
                            </span>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>

                  <div className="card">
                    <div className="card-title">场下联防换宠建议（已自动排除阵亡精灵）</div>
                    {payload.advice.switch_recommendations.length === 0 ? (
                      <div style={{ fontSize: 12, color: "#94a3b8" }}>
                        请在“我的 6 宠队伍”中配置队伍以计算换防建议
                      </div>
                    ) : (
                      payload.advice.switch_recommendations.map((sw, idx) => (
                        <div className="skill-row" key={sw.pet_name}>
                          <div>
                            <b>
                              #{idx + 1} {sw.pet_name}
                            </b>{" "}
                            <span className="pill">{sw.types.join("/")}</span>{" "}
                            <span className="pill">速 {sw.speed_est}</span>
                            <div style={{ fontSize: 12, color: "#94a3b8", marginTop: 3 }}>
                              {sw.reason}
                            </div>
                          </div>
                          <span className={`pill ${idx === 0 && sw.score >= 65 ? "best" : ""}`}>
                            评分 {sw.score}
                          </span>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              </>
            )}
          </>
        )}

        {tab === "team" && userTeam && (
          <div className="card">
            <div style={{ display: "flex", gap: 8, marginBottom: 12, flexWrap: "wrap", alignItems: "center", justifyContent: "space-between" }}>
              <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
                <button
                  className={`tab-btn ${teamSubTab === "live" ? "active" : ""}`}
                  onClick={() => setTeamSubTab("live")}
                >
                  🎲 本局自动识队（随机/实机模式）
                  {payload?.is_random_team_mode ? " [生效中]" : ""}
                </button>
                <button
                  className={`tab-btn ${teamSubTab === "preset" ? "active" : ""}`}
                  onClick={() => setTeamSubTab("preset")}
                >
                  📌 我的固定队预设
                </button>
                <button
                  className={`tab-btn ${teamSubTab === "meta" ? "active" : ""}`}
                  onClick={() => setTeamSubTab("meta")}
                >
                  🔥 版本热门阵容 (S5)
                </button>
              </div>
              {teamSubTab === "live" && (
                <button className="btn secondary" onClick={handleApplyLiveToPreset}>
                  将本局阵容存入固定队
                </button>
              )}
              {teamSubTab === "preset" && (
                <button className="btn" onClick={handleSaveTeam}>
                  保存队伍配置并重算
                </button>
              )}
            </div>

            {teamSaveMsg && (
              <div style={{ color: "#4ade80", fontSize: 12, marginBottom: 8 }}>{teamSaveMsg}</div>
            )}

            {teamSubTab === "meta" ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                <div style={{ fontSize: 12, color: "#94a3b8" }}>
                  结合 S5「圣龙宝藏」赛季高分段攻略与本地图鉴库核对整理，点击任意阵容右上角即可一键导入固定队预设：
                </div>
                {metaTeams.map((mt) => (
                  <div className="card" key={mt.id} style={{ background: "#121722" }}>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap", marginBottom: 6 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                        <span className={`pill ${mt.tier === "T0" ? "best" : ""}`}>{mt.tier}</span>
                        <b style={{ fontSize: 14, color: "#f8fafc" }}>{mt.name}</b>
                        <span className="pill">{mt.playstyle}</span>
                      </div>
                      <button className="btn" style={{ padding: "6px 12px", fontSize: 12 }} onClick={() => handleApplyMetaTeam(mt)}>
                        ⚡ 一键导入为固定队预设
                      </button>
                    </div>
                    <div style={{ fontSize: 12, color: "#cbd5e1", marginBottom: 8 }}>{mt.summary}</div>
                    <div className="grid-2" style={{ gap: 8 }}>
                      {mt.slots.map((s, sIdx) => (
                        <div
                          key={`${mt.id}_${s.pet_name}_${sIdx}`}
                          style={{
                            background: "#0d121d",
                            border: "1px solid #222a3a",
                            borderRadius: 8,
                            padding: "8px 10px",
                            fontSize: 12,
                          }}
                        >
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 4 }}>
                            <b style={{ color: "#7dd3fc" }}>
                              #{sIdx + 1} {s.pet_name}
                            </b>
                            <span className="pill">{s.role}</span>
                          </div>
                          <div style={{ color: "#e2e8f0", fontSize: 11 }}>
                            性格：<b>{s.nature}</b> · 天分：{s.ivs.map((k) => IV_KEYS.find((x) => x.key === k)?.label ?? k).join(" / ")}
                          </div>
                          <div style={{ display: "flex", flexWrap: "wrap", gap: 4, marginTop: 4 }}>
                            {s.skills.map((sk) => (
                              <span key={sk} className="pill">
                                {sk}
                              </span>
                            ))}
                          </div>
                          {s.note && (
                            <div style={{ color: "#94a3b8", fontSize: 11, marginTop: 4 }}>{s.note}</div>
                          )}
                        </div>
                      ))}
                    </div>
                    {mt.tips.length > 0 && (
                      <div style={{ marginTop: 8, paddingTop: 6, borderTop: "1px solid #1e2534", fontSize: 11, color: "#fbbf24" }}>
                        {mt.tips.map((tip, tIdx) => (
                          <div key={tIdx}>★ {tip}</div>
                        ))}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            ) : teamSubTab === "live" ? (
              <div>
                <div style={{ fontSize: 12, color: "#94a3b8", marginBottom: 10 }}>
                  {payload?.is_random_team_mode
                    ? "已检测到随机/动态阵容：直接根据选首发读到的精灵 + 实测 HP 反推生命天分，并在每只宠物上场时自动记住其 4 个技能；以下修改仅作用于本局，不会覆盖你的固定队存档。"
                    : "选首发画面会自动填充 6 宠与满血 HP（若全部匹配你的固定队预设，则自动套用你的性格与天分；若为随机宠，则进入不覆盖预设的本局随机模式）。"}
                </div>
                <div className="grid-2">
                  {(payload?.live_team?.slots ?? userTeam.slots).map((slot, idx) => {
                    const autoInfo = payload?.state.auto_team_slots?.find(
                      (a) => a.pet_name === slot.pet_name
                    );
                    const isFainted = (payload?.state.self_fainted_pets ?? []).includes(slot.pet_name);
                    return (
                      <div
                        className="card"
                        key={`${slot.pet_name}_${idx}`}
                        style={{
                          background: "#121722",
                          borderColor: isFainted ? "rgba(239,68,68,0.55)" : undefined,
                          opacity: isFainted ? 0.72 : 1,
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
                          <b style={{ fontSize: 13 }}>
                            #{idx + 1} {slot.pet_name}
                          </b>
                          <div style={{ display: "flex", gap: 4, flexWrap: "wrap", alignItems: "center" }}>
                            {(slot.hp_max_override ?? autoInfo?.hp_max) && (
                              <span className="pill best">
                                HP {slot.hp_max_override ?? autoInfo?.hp_max}
                              </span>
                            )}
                            {slot.exact_speed && (
                              <span className="pill best">⚡实测速 {slot.exact_speed}</span>
                            )}
                            {autoInfo?.inferred_hp_iv != null && (
                              <span className="pill">
                                {autoInfo.inferred_hp_iv ? "含生命天分" : "无生命天分"}
                              </span>
                            )}
                            {payload && (
                              <button
                                type="button"
                                className="pill"
                                style={{
                                  border: isFainted ? "1px solid #ef4444" : "1px solid #334155",
                                  background: isFainted ? "rgba(239,68,68,0.2)" : undefined,
                                  color: isFainted ? "#fca5a5" : undefined,
                                  cursor: "pointer",
                                }}
                                onClick={() => handleToggleFainted("self", slot.pet_name)}
                              >
                                {isFainted ? "💀 已阵亡(点恢复)" : "存活(标阵亡)"}
                              </button>
                            )}
                          </div>
                        </div>

                        <select
                          className="input"
                          value={slot.nature}
                          onChange={(e) =>
                            handleUpdateLiveSlot(
                              slot.pet_name,
                              e.target.value,
                              slot.ivs,
                              slot.bloodline
                            )
                          }
                        >
                          {NATURES.map((n) => (
                            <option key={n} value={n}>
                              {n}
                            </option>
                          ))}
                        </select>

                        <div style={{ display: "flex", flexWrap: "wrap", gap: 8, marginTop: 8, fontSize: 12 }}>
                          <span style={{ color: "#94a3b8" }}>本局天分(可选微调):</span>
                          {IV_KEYS.map((iv) => (
                            <label key={iv.key} style={{ display: "flex", alignItems: "center", gap: 3 }}>
                              <input
                                type="checkbox"
                                checked={slot.ivs.includes(iv.key)}
                                onChange={() => {
                                  const nextIvs = slot.ivs.includes(iv.key)
                                    ? slot.ivs.filter((k) => k !== iv.key)
                                    : slot.ivs.length < 3
                                    ? [...slot.ivs, iv.key]
                                    : slot.ivs;
                                  handleUpdateLiveSlot(
                                    slot.pet_name,
                                    slot.nature,
                                    nextIvs,
                                    slot.bloodline
                                  );
                                }}
                              />
                              {iv.label}
                            </label>
                          ))}
                        </div>

                        <div style={{ marginTop: 8, display: "flex", flexWrap: "wrap", gap: 4 }}>
                          {slot.skills.length === 0 ? (
                            <span style={{ fontSize: 11, color: "#64748b" }}>
                              待上场自动识别技能（无需手填）
                            </span>
                          ) : (
                            slot.skills.map((sk) => (
                              <span key={sk} className="pill">
                                {sk}
                              </span>
                            ))
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            ) : (
              <div>
                <div style={{ fontSize: 12, color: "#94a3b8", marginBottom: 10 }}>
                  用于固定天梯队伍：配置好后保存到本地 `data/user_team.json`，选首发命中时会自动套用此预设。
                </div>
                <div className="grid-2">
                  {userTeam.slots.map((slot, idx) => (
                    <div className="card" key={idx} style={{ background: "#121722" }}>
                      <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                        槽位 {idx + 1}
                      </div>
                      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
                        <PetCombobox
                          value={slot.pet_name}
                          options={knowledge?.pet_names ?? []}
                          onChange={(val) => updateTeamSlot(idx, { pet_name: val })}
                          placeholder="点击选择或输入关键词搜索精灵"
                        />
                        <select
                          className="input"
                          value={slot.nature}
                          onChange={(e) => updateTeamSlot(idx, { nature: e.target.value })}
                        >
                          {NATURES.map((n) => (
                            <option key={n} value={n}>
                              {n}
                            </option>
                          ))}
                        </select>
                      </div>
                      <div
                        style={{
                          display: "flex",
                          flexWrap: "wrap",
                          gap: 8,
                          marginTop: 8,
                          fontSize: 12,
                        }}
                      >
                        <span style={{ color: "#94a3b8" }}>10天分(最多3项):</span>
                        {IV_KEYS.map((iv) => (
                          <label key={iv.key} style={{ display: "flex", alignItems: "center", gap: 3 }}>
                            <input
                              type="checkbox"
                              checked={slot.ivs.includes(iv.key)}
                              onChange={() => toggleSlotIv(idx, iv.key)}
                            />
                            {iv.label}
                          </label>
                        ))}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}

        {tab === "dex" && knowledge && (
          <>
            <div className="card">
              <div className="card-title">
                搜索全量数据库（{knowledge.pet_count} 精灵 · {knowledge.skill_count} 技能 ·{" "}
                {knowledge.ability_count} 特性 · {knowledge.mark_count} 印记）
              </div>
              <input
                className="input"
                value={dexQuery}
                onChange={(e) => handleDexSearch(e.target.value)}
                placeholder="输入精灵名、技能名或属性（如: 迪莫、鸭吉吉、电、当头棒喝）..."
              />
            </div>

            <div className="grid-2">
              <div className="card">
                <div className="card-title">精灵匹配结果（点击查看可学技能池）</div>
                <div style={{ maxHeight: 340, overflowY: "auto", fontSize: 12 }}>
                  {dexResults.pets.map((p) => (
                    <div
                      key={p.id}
                      onClick={() => handleSelectPet(p.name)}
                      style={{
                        padding: "6px 8px",
                        borderBottom: "1px solid #222a3a",
                        cursor: "pointer",
                      }}
                    >
                      <b>{p.name}</b> ({p.types.join("/")}) · 生命{p.base_stats.hp}/物攻
                      {p.base_stats.atk}/魔攻{p.base_stats.matk}/速度{p.base_stats.spd}
                      {p.traits.length > 0 && (
                        <div style={{ color: "#93c5fd" }}>特性: {p.traits.join(" / ")}</div>
                      )}
                    </div>
                  ))}
                </div>
              </div>

              <div className="card">
                <div className="card-title">
                  {selectedPet
                    ? `${selectedPet.pet.name} · 可学技能 (${selectedPet.learnset.length})`
                    : "技能匹配与印记 / 星陨工具"}
                </div>
                {selectedPet ? (
                  <div style={{ maxHeight: 340, overflowY: "auto", fontSize: 12 }}>
                    <div style={{ marginBottom: 8, color: "#cbd5e1" }}>
                      {selectedPet.pet.evo_chain && `进化链: ${selectedPet.pet.evo_chain} · `}
                      {selectedPet.pet.notes}
                    </div>
                    {selectedPet.learnset.map((sk) => (
                      <div key={sk.name} style={{ padding: "4px 0", borderBottom: "1px solid #1e2534" }}>
                        <b>{sk.name}</b> ({sk.type} · {sk.category} · ★{sk.cost}
                        {sk.power ? ` · 威力${sk.power}` : ""})
                        <div style={{ color: "#94a3b8" }}>{sk.effect_summary}</div>
                      </div>
                    ))}
                  </div>
                ) : (
                  <div style={{ maxHeight: 340, overflowY: "auto", fontSize: 12 }}>
                    {dexResults.skills.length > 0 ? (
                      dexResults.skills.map((sk) => (
                        <div key={sk.name} style={{ padding: "5px 0", borderBottom: "1px solid #222a3a" }}>
                          <b>{sk.name}</b> ({sk.type} · {sk.category} · ★{sk.cost}
                          {sk.power ? ` · 威力${sk.power}` : ""})
                          <div style={{ color: "#94a3b8" }}>{sk.effect_summary}</div>
                        </div>
                      ))
                    ) : (
                      knowledge.marks.map((m) => (
                        <div key={m.name} style={{ padding: "5px 0", borderBottom: "1px solid #222a3a" }}>
                          <b>{m.name}</b>：{m.description}
                        </div>
                      ))
                    )}
                  </div>
                )}
              </div>
            </div>

            <div className="card">
              <div className="card-title">星陨印记斩杀计算 (x² + 24x - 24)</div>
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <span>星陨层数:</span>
                <input
                  type="range"
                  min={0}
                  max={20}
                  value={starfallStacks}
                  onChange={(e) => handleStarfallChange(Number(e.target.value))}
                />
                <b>
                  {starfallStacks} 层 → 固定引爆伤害 {starfallDmg}
                </b>
              </div>
            </div>
          </>
        )}

      </main>
    </div>
  );
}

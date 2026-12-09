import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AnalysisPayload } from "./types";

interface KnowledgeSummary {
  types: string[];
  type_chart: Record<string, Record<string, number>>;
  pets: Array<{
    id: string;
    name: string;
    types: string[];
    base_stats: Record<string, number>;
    traits: string[];
    notes: string;
  }>;
  skill_count: number;
}

export function App() {
  const [tab, setTab] = useState<"battle" | "dex">("battle");
  const [payload, setPayload] = useState<AnalysisPayload | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string>("");
  const [liveActive, setLiveActive] = useState(false);
  const [hudVisible, setHudVisible] = useState(false);
  const [windowFound, setWindowFound] = useState<string>("未检测");
  const [observedInput, setObservedInput] = useState("");
  const [imagePathInput, setImagePathInput] = useState("");
  const [knowledge, setKnowledge] = useState<KnowledgeSummary | null>(null);
  const [starfallStacks, setStarfallStacks] = useState(5);
  const [starfallDmg, setStarfallDmg] = useState(121);
  const [errorMsg, setErrorMsg] = useState("");

  useEffect(() => {
    invoke<KnowledgeSummary>("get_knowledge_summary")
      .then(setKnowledge)
      .catch((e) => setErrorMsg(String(e)));

    invoke<string>("get_sample_image_data_url")
      .then(setPreviewUrl)
      .catch(() => {});

    refreshWindowStatus();

    const unlisten = listen<AnalysisPayload>("battle-update", (ev) => {
      setPayload(ev.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  async function refreshWindowStatus() {
    try {
      const info = await invoke<{ found: boolean; width?: number; height?: number }>(
        "detect_game_window"
      );
      setWindowFound(info.found ? `已检测到游戏 (${info.width}x${info.height})` : "未找到游戏窗口（将回退主屏）");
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

  async function handleToggleLive() {
    setErrorMsg("");
    try {
      if (liveActive) {
        await invoke("stop_live_capture");
        setLiveActive(false);
      } else {
        await refreshWindowStatus();
        await invoke("start_live_capture", {
          intervalMs: 450,
          observedSkills: parseObserved(),
        });
        setLiveActive(true);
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
          <div className="brand-sub">纯只读视觉战术悬浮助手 · Rust + ONNX</div>
        </div>

        <div className="card">
          <div className="card-title">窗口与采集控制</div>
          <div style={{ fontSize: 12, color: "#94a3b8", marginBottom: 8 }}>{windowFound}</div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            <button
              className={`btn ${liveActive ? "danger" : ""}`}
              onClick={handleToggleLive}
            >
              {liveActive ? "停止实时识别" : "开始实时识别 (WGC/BitBlt)"}
            </button>
            <button
              className={`btn ${hudVisible ? "active-good" : "secondary"}`}
              onClick={handleToggleHud}
            >
              {hudVisible ? "隐藏游戏透明叠层 HUD" : "开启游戏透明叠层 HUD"}
            </button>
            <button className="btn secondary" onClick={handleAnalyzeSample}>
              加载实战示例图 (鸭吉吉)
            </button>
            <button className="btn secondary" onClick={refreshWindowStatus}>
              重新扫描游戏窗口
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
            className={`tab-btn ${tab === "dex" ? "active" : ""}`}
            onClick={() => setTab("dex")}
          >
            图鉴数据库 &amp; 星陨公式
          </button>
        </div>

        {tab === "battle" && (
          <>
            <div className="card">
              <div className="card-title">
                BetterGI 式透明叠层实时预览
                {payload && (
                  <span style={{ color: "#94a3b8", fontWeight: 400, marginLeft: 10 }}>
                    {payload.source_label} · 耗时 {payload.latency_ms} ms
                  </span>
                )}
              </div>
              <div className="preview-stage">
                {previewUrl ? (
                  <img src={previewUrl} alt="PVP 画面预览" />
                ) : (
                  <div style={{ padding: 40, color: "#64748b" }}>点击左侧“加载实战示例图”查看叠层效果</div>
                )}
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
                        {payload.state.self_unit.hp_current ?? "?"}/{payload.state.self_unit.hp_max ?? "?"} · 能量 ★
                        {payload.state.self_unit.energy ?? "?"}
                      </div>
                      <div>
                        <b>敌方：</b>
                        {payload.advice.enemy_name} ({payload.advice.enemy_types.join("/")}) Lv.
                        {payload.state.enemy_unit.level} · HP{" "}
                        {payload.state.enemy_unit.hp_percent ?? "?"}% · 能量 ★
                        {payload.state.enemy_unit.energy ?? "?"}
                      </div>
                      <div>
                        <b>速度线：</b>
                        {payload.advice.speed_comparison}
                      </div>
                      {payload.advice.matchup_notes.map((n, i) => (
                        <div key={i} style={{ color: "#93c5fd" }}>
                          • {n}
                        </div>
                      ))}
                    </div>
                  </div>

                  <div className="card">
                    <div className="card-title">敌方主流配招与威胁</div>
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
                  </div>
                </div>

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
                        <div style={{ fontSize: 12, color: "#94a3b8", marginTop: 3 }}>{ev.reason}</div>
                      </div>
                      <span className={`pill ${idx === 0 ? "best" : ""}`}>评分 {ev.score}</span>
                    </div>
                  ))}
                </div>
              </>
            )}
          </>
        )}

        {tab === "dex" && knowledge && (
          <div className="grid-2">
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
              <div className="card-title" style={{ marginTop: 14 }}>
                已内置 18 属性 ({knowledge.types.length}) &amp; 技能库 ({knowledge.skill_count})
              </div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                {knowledge.types.map((t) => (
                  <span key={t} className="pill">
                    {t}
                  </span>
                ))}
              </div>
            </div>

            <div className="card">
              <div className="card-title">已内置精灵 ({knowledge.pets.length})</div>
              <div style={{ maxHeight: 420, overflowY: "auto", fontSize: 12 }}>
                {knowledge.pets.map((p) => (
                  <div key={p.id} style={{ padding: "6px 0", borderBottom: "1px solid #222a3a" }}>
                    <b>{p.name}</b> ({p.types.join("/")}) · 种族值 生命{p.base_stats.hp}/物攻
                    {p.base_stats.atk}/魔攻{p.base_stats.matk}/速度{p.base_stats.spd}
                    <div style={{ color: "#94a3b8" }}>{p.notes}</div>
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}

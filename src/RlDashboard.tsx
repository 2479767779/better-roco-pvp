import { useEffect, useMemo, useState } from "react";
import type { BattleTraceRecord, RlDashboardData, RlHistoryPoint } from "./types";

const SERVER_URL = "http://127.0.0.1:8765";

const STAGE_LABELS: Record<string, string> = {
  Random: "阶段 1 · 随机对手热身",
  Heuristic: "阶段 2 · 启发式教练对抗",
  SelfPlay: "阶段 3 · 历史快照自博弈",
};

function formatBytes(bytes: number): string {
  if (!bytes) return "-";
  if (bytes < 1024) return `${bytes} B`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function classifyEvent(ev: string): string {
  if (ev.includes("FAINTED") || ev.includes("WINNER")) return "ev-faint";
  if (ev.includes("COUNTER")) return "ev-counter";
  if (ev.includes("Switch") || ev.includes("Swift")) return "ev-switch";
  if (ev.includes("星陨引爆") || ev.includes("DoT") || ev.includes("棘刺") || ev.includes("降灵")) {
    return "ev-dot";
  }
  if (ev.includes("took")) return "ev-dmg";
  return "ev-normal";
}

function WinRateChart({ history }: { history: RlHistoryPoint[] }) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const w = 620;
  const h = 230;
  const padL = 44;
  const padR = 16;
  const padT = 18;
  const padB = 30;
  const innerW = w - padL - padR;
  const innerH = h - padT - padB;

  if (history.length === 0) {
    return <div className="rl-empty">暂无训练曲线数据，请先运行训练或导出脚本。</div>;
  }

  const maxUpd = Math.max(...history.map((d) => d.update), 1);
  const minUpd = Math.min(...history.map((d) => d.update), 0);
  const span = Math.max(maxUpd - minUpd, 1);

  const xOf = (upd: number) => padL + ((upd - minUpd) / span) * innerW;
  const yOf = (wr: number) => padT + (1 - Math.max(0, Math.min(1, wr))) * innerH;

  const stageBands = useMemo(() => {
    const groups: Array<{ stage: string; x1: number; x2: number }> = [];
    for (let i = 0; i < history.length; i++) {
      const st = history[i].stage;
      const xStart = i === 0 ? padL : (xOf(history[i - 1].update) + xOf(history[i].update)) * 0.5;
      const xEnd =
        i === history.length - 1
          ? padL + innerW
          : (xOf(history[i].update) + xOf(history[i + 1].update)) * 0.5;
      const last = groups[groups.length - 1];
      if (last && last.stage === st) {
        last.x2 = xEnd;
      } else {
        groups.push({ stage: st, x1: xStart, x2: xEnd });
      }
    }
    return groups;
  }, [history]);

  const randPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yOf(p.vs_random_wr).toFixed(1)}`)
    .join(" ");
  const heurPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yOf(p.vs_heuristic_wr).toFixed(1)}`)
    .join(" ");

  const active = hoverIdx !== null ? history[hoverIdx] : history[history.length - 1];

  return (
    <div>
      <div className="rl-chart-legend">
        <span>
          <i className="dot" style={{ background: "#22c55e" }} /> 对阵 RandomAgent
        </span>
        <span>
          <i className="dot" style={{ background: "#38bdf8" }} /> 对阵 HeuristicAgent
        </span>
        <span style={{ marginLeft: "auto", color: "#cbd5e1" }}>
          Upd #{active.update} ({active.stage}) · Rand {(active.vs_random_wr * 100).toFixed(1)}% · Heur{" "}
          {(active.vs_heuristic_wr * 100).toFixed(1)}%
        </span>
      </div>
      <svg viewBox={`0 0 ${w} ${h}`} className="rl-svg-chart">
        {stageBands.map((b, idx) => {
          const fill =
            b.stage === "Random"
              ? "rgba(148, 163, 184, 0.08)"
              : b.stage === "Heuristic"
              ? "rgba(56, 189, 248, 0.08)"
              : "rgba(168, 85, 247, 0.09)";
          return (
            <g key={idx}>
              <rect x={b.x1} y={padT} width={Math.max(0, b.x2 - b.x1)} height={innerH} fill={fill} />
              {b.x2 - b.x1 > 55 && (
                <text x={(b.x1 + b.x2) / 2} y={padT + 12} textAnchor="middle" fontSize="10" fill="#94a3b8">
                  {b.stage}
                </text>
              )}
            </g>
          );
        })}

        {[0, 0.25, 0.5, 0.75, 1.0].map((tick) => {
          const y = yOf(tick);
          return (
            <g key={tick}>
              <line x1={padL} y1={y} x2={padL + innerW} y2={y} stroke="#263044" strokeDasharray="3 3" />
              <text x={padL - 6} y={y + 3} textAnchor="end" fontSize="10" fill="#64748b">
                {Math.round(tick * 100)}%
              </text>
            </g>
          );
        })}

        <path d={randPath} fill="none" stroke="#22c55e" strokeWidth="2.4" />
        <path d={heurPath} fill="none" stroke="#38bdf8" strokeWidth="2.4" />

        {history.map((p, i) => {
          const cx = xOf(p.update);
          return (
            <g key={p.update} onMouseEnter={() => setHoverIdx(i)} onMouseLeave={() => setHoverIdx(null)}>
              <circle cx={cx} cy={yOf(p.vs_random_wr)} r={hoverIdx === i ? 4.5 : 2.8} fill="#22c55e" />
              <circle cx={cx} cy={yOf(p.vs_heuristic_wr)} r={hoverIdx === i ? 4.5 : 2.8} fill="#38bdf8" />
              <rect
                x={cx - innerW / Math.max(history.length * 2, 2)}
                y={padT}
                width={innerW / Math.max(history.length, 1)}
                height={innerH}
                fill="transparent"
                style={{ cursor: "crosshair" }}
              />
            </g>
          );
        })}

        <text x={padL} y={h - 6} fontSize="10" fill="#64748b">
          Upd {minUpd}
        </text>
        <text x={padL + innerW} y={h - 6} textAnchor="end" fontSize="10" fill="#64748b">
          Upd {maxUpd} ({(active.total_steps / 1000).toFixed(1)}k steps)
        </text>
      </svg>
    </div>
  );
}

function LossEntropyChart({ history }: { history: RlHistoryPoint[] }) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const w = 620;
  const h = 230;
  const padL = 44;
  const padR = 44;
  const padT = 18;
  const padB = 30;
  const innerW = w - padL - padR;
  const innerH = h - padT - padB;

  if (history.length === 0) {
    return <div className="rl-empty">暂无收敛曲线数据。</div>;
  }

  const maxUpd = Math.max(...history.map((d) => d.update), 1);
  const minUpd = Math.min(...history.map((d) => d.update), 0);
  const span = Math.max(maxUpd - minUpd, 1);

  const maxLoss = Math.max(...history.map((d) => d.value_loss), 0.15);
  const maxEnt = Math.max(...history.map((d) => d.entropy), 1.5);

  const xOf = (upd: number) => padL + ((upd - minUpd) / span) * innerW;
  const yLoss = (v: number) => padT + (1 - Math.min(1, v / maxLoss)) * innerH;
  const yEnt = (v: number) => padT + (1 - Math.min(1, v / maxEnt)) * innerH;

  const lossPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yLoss(p.value_loss).toFixed(1)}`)
    .join(" ");
  const entPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yEnt(p.entropy).toFixed(1)}`)
    .join(" ");

  const active = hoverIdx !== null ? history[hoverIdx] : history[history.length - 1];

  return (
    <div>
      <div className="rl-chart-legend">
        <span>
          <i className="dot" style={{ background: "#f59e0b" }} /> Value Loss
        </span>
        <span>
          <i className="dot" style={{ background: "#c084fc" }} /> Policy Entropy
        </span>
        <span style={{ marginLeft: "auto", color: "#cbd5e1" }}>
          Upd #{active.update} · vLoss {active.value_loss.toFixed(3)} · Entropy {active.entropy.toFixed(3)}
        </span>
      </div>
      <svg viewBox={`0 0 ${w} ${h}`} className="rl-svg-chart">
        {[0, 0.5, 1.0].map((frac) => {
          const y = padT + (1 - frac) * innerH;
          return (
            <g key={frac}>
              <line x1={padL} y1={y} x2={padL + innerW} y2={y} stroke="#263044" strokeDasharray="3 3" />
              <text x={padL - 6} y={y + 3} textAnchor="end" fontSize="10" fill="#f59e0b">
                {(frac * maxLoss).toFixed(2)}
              </text>
              <text x={padL + innerW + 6} y={y + 3} textAnchor="start" fontSize="10" fill="#c084fc">
                {(frac * maxEnt).toFixed(2)}
              </text>
            </g>
          );
        })}

        <path d={lossPath} fill="none" stroke="#f59e0b" strokeWidth="2.2" />
        <path d={entPath} fill="none" stroke="#c084fc" strokeWidth="2.2" />

        {history.map((p, i) => {
          const cx = xOf(p.update);
          return (
            <g key={p.update} onMouseEnter={() => setHoverIdx(i)} onMouseLeave={() => setHoverIdx(null)}>
              <circle cx={cx} cy={yLoss(p.value_loss)} r={hoverIdx === i ? 4.2 : 2.5} fill="#f59e0b" />
              <circle cx={cx} cy={yEnt(p.entropy)} r={hoverIdx === i ? 4.2 : 2.5} fill="#c084fc" />
              <rect
                x={cx - innerW / Math.max(history.length * 2, 2)}
                y={padT}
                width={innerW / Math.max(history.length, 1)}
                height={innerH}
                fill="transparent"
                style={{ cursor: "crosshair" }}
              />
            </g>
          );
        })}
      </svg>
    </div>
  );
}

function TraceReplayViewer({ traces }: { traces: BattleTraceRecord[] }) {
  const [traceIdx, setTraceIdx] = useState(0);
  const [turnIdx, setTurnIdx] = useState(0);
  const [autoPlay, setAutoPlay] = useState(false);

  const trace = traces[traceIdx] ?? null;

  useEffect(() => {
    setTurnIdx(0);
    setAutoPlay(false);
  }, [traceIdx]);

  useEffect(() => {
    if (!autoPlay || !trace || trace.turns.length === 0) return;
    const timer = window.setInterval(() => {
      setTurnIdx((cur) => {
        if (cur + 1 >= trace.turns.length) {
          setAutoPlay(false);
          return cur;
        }
        return cur + 1;
      });
    }, 850);
    return () => window.clearInterval(timer);
  }, [autoPlay, trace]);

  if (!trace || trace.turns.length === 0) {
    return <div className="rl-empty">暂无战斗回放录像，运行 `python rl/export_dashboard_data.py` 可自动录制。</div>;
  }

  const curTurn = trace.turns[Math.min(turnIdx, trace.turns.length - 1)];

  return (
    <div>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 8, alignItems: "center", marginBottom: 10 }}>
        {traces.map((t, i) => (
          <button
            key={t.title}
            className={`tab-btn ${traceIdx === i ? "active" : ""}`}
            style={{ fontSize: 12, padding: "5px 10px" }}
            onClick={() => setTraceIdx(i)}
          >
            {t.title}
          </button>
        ))}
        <span className="pill best" style={{ marginLeft: "auto" }}>
          胜者: {trace.winner} · 共 {trace.total_turns} 回合
        </span>
      </div>

      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 10 }}>
        <button
          className="btn secondary"
          style={{ padding: "5px 10px", fontSize: 12 }}
          onClick={() => {
            setAutoPlay(false);
            setTurnIdx((v) => Math.max(0, v - 1));
          }}
        >
          上一回合
        </button>
        <button
          className="btn secondary"
          style={{ padding: "5px 10px", fontSize: 12 }}
          onClick={() => {
            if (turnIdx + 1 >= trace.turns.length) setTurnIdx(0);
            setAutoPlay((p) => !p);
          }}
        >
          {autoPlay ? "暂停" : "自动播放"}
        </button>
        <button
          className="btn secondary"
          style={{ padding: "5px 10px", fontSize: 12 }}
          onClick={() => {
            setAutoPlay(false);
            setTurnIdx((v) => Math.min(trace.turns.length - 1, v + 1));
          }}
        >
          下一回合
        </button>
        <input
          type="range"
          min={0}
          max={trace.turns.length - 1}
          value={turnIdx}
          onChange={(e) => {
            setAutoPlay(false);
            setTurnIdx(Number(e.target.value));
          }}
          style={{ flex: 1 }}
        />
        <span style={{ fontSize: 12, color: "#94a3b8", minWidth: 85, textAlign: "right" }}>
          Turn {curTurn.turn} / {trace.turns.length}
        </span>
      </div>

      <div className="rl-trace-box">
        {curTurn.events.map((ev, i) => (
          <div key={i} className={`rl-trace-line ${classifyEvent(ev)}`}>
            {ev}
          </div>
        ))}
      </div>
    </div>
  );
}

export function RlDashboard() {
  const [data, setData] = useState<RlDashboardData | null>(null);
  const [serverLive, setServerLive] = useState(false);
  const [loading, setLoading] = useState(true);
  const [showTrainPanel, setShowTrainPanel] = useState(false);
  const [updatesInput, setUpdatesInput] = useState(120);
  const [envsInput, setEnvsInput] = useState(32);
  const [lrInput, setLrInput] = useState(0.0004);
  const [actionMsg, setActionMsg] = useState("");

  async function fetchReport() {
    try {
      const ctrl = new AbortController();
      const timer = window.setTimeout(() => ctrl.abort(), 1400);
      const res = await fetch(`${SERVER_URL}/api/report`, { signal: ctrl.signal });
      window.clearTimeout(timer);
      if (res.ok) {
        const json = (await res.json()) as RlDashboardData;
        setData(json);
        setServerLive(true);
        setLoading(false);
        return;
      }
    } catch {
      setServerLive(false);
    }

    try {
      const res = await fetch(`/rl_dashboard_data.json?t=${Date.now()}`);
      if (res.ok) {
        const json = (await res.json()) as RlDashboardData;
        setData(json);
      }
    } catch {
      // ignore
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    fetchReport();
  }, []);

  useEffect(() => {
    if (!serverLive) return;
    const isRunning = data?.server?.running || data?.meta?.status === "running";
    const interval = window.setInterval(fetchReport, isRunning ? 1500 : 6000);
    return () => window.clearInterval(interval);
  }, [serverLive, data?.server?.running, data?.meta?.status]);

  async function handleStartTrain() {
    setActionMsg("");
    try {
      const res = await fetch(`${SERVER_URL}/api/train`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          updates: updatesInput,
          envs: envsInput,
          lr: lrInput,
        }),
      });
      const j = await res.json();
      setActionMsg(j.message || "已发送训练请求");
      fetchReport();
    } catch {
      setActionMsg("未检测到本地训练服务，请先运行: python rl/dashboard_server.py");
    }
  }

  async function handleStopTrain() {
    try {
      const res = await fetch(`${SERVER_URL}/api/stop`, { method: "POST" });
      const j = await res.json();
      setActionMsg(j.message || "已停止");
      fetchReport();
    } catch {
      // ignore
    }
  }

  if (loading && !data) {
    return <div className="card">正在加载自博弈强化学习训练报告...</div>;
  }

  if (!data) {
    return (
      <div className="card">
        <div className="card-title">未找到训练报告数据</div>
        <div style={{ fontSize: 13, color: "#94a3b8", lineHeight: 1.7 }}>
          请先在项目根目录运行：
          <pre className="rl-cmd">python rl/train_ppo.py --updates 120 &amp;&amp; python rl/export_dashboard_data.py</pre>
        </div>
      </div>
    );
  }

  const meta = data.meta;
  const db = data.db_stats;
  const latestPt = data.history[data.history.length - 1];
  const isRunning = Boolean(data.server?.running || meta?.status === "running");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div className="card">
        <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 10 }}>
          <div>
            <div className="card-title" style={{ marginBottom: 2, fontSize: 15 }}>
              PPO 自博弈强化学习训练与竞技场评测看板
            </div>
            <div style={{ fontSize: 12, color: "#94a3b8" }}>
              网络结构: {meta.obs_dim} → {meta.hidden} → {meta.hidden} → ({meta.num_actions} 动作 logits + 胜率价值) ·
              更新于 {meta.updated_at}
            </div>
          </div>

          <div style={{ marginLeft: "auto", display: "flex", gap: 8, alignItems: "center" }}>
            <span className={`pill ${isRunning ? "best" : ""}`}>
              {isRunning
                ? `训练中 (${meta.updates_completed}/${meta.total_updates})`
                : meta.status === "completed"
                ? "已完成训练"
                : "静态快照"}
            </span>
            <span className={`pill ${serverLive ? "best" : ""}`}>
              {serverLive ? "实时服务已连接 :8765" : "离线静态报告模式"}
            </span>
            <button className="btn secondary" style={{ padding: "6px 10px", fontSize: 12 }} onClick={fetchReport}>
              刷新数据
            </button>
            <button
              className="btn"
              style={{ padding: "6px 12px", fontSize: 12 }}
              onClick={() => setShowTrainPanel((s) => !s)}
            >
              {showTrainPanel ? "收起训练控制台" : "启动新一轮训练"}
            </button>
          </div>
        </div>

        {showTrainPanel && (
          <div className="rl-train-drawer">
            {serverLive ? (
              <div style={{ display: "flex", flexWrap: "wrap", gap: 10, alignItems: "flex-end" }}>
                <label className="rl-field">
                  <span>训练轮数 (Updates)</span>
                  <input
                    className="input"
                    type="number"
                    min={15}
                    max={500}
                    value={updatesInput}
                    onChange={(e) => setUpdatesInput(Number(e.target.value))}
                  />
                </label>
                <label className="rl-field">
                  <span>并行环境数 (Envs)</span>
                  <input
                    className="input"
                    type="number"
                    min={4}
                    max={64}
                    value={envsInput}
                    onChange={(e) => setEnvsInput(Number(e.target.value))}
                  />
                </label>
                <label className="rl-field">
                  <span>学习率 (LR)</span>
                  <input
                    className="input"
                    type="number"
                    step={0.0001}
                    value={lrInput}
                    onChange={(e) => setLrInput(Number(e.target.value))}
                  />
                </label>
                {!isRunning ? (
                  <button className="btn" onClick={handleStartTrain}>
                    开始自博弈训练
                  </button>
                ) : (
                  <button className="btn danger" onClick={handleStopTrain}>
                    停止训练
                  </button>
                )}
              </div>
            ) : (
              <div style={{ fontSize: 12, color: "#cbd5e1" }}>
                当前为纯前端预览模式。如需直接在网页里点击启动/监控训练，请先在终端运行：
                <pre className="rl-cmd">python rl/dashboard_server.py</pre>
              </div>
            )}
            {actionMsg && <div style={{ fontSize: 12, color: "#4ade80", marginTop: 6 }}>{actionMsg}</div>}
            {data.server?.logs && data.server.logs.length > 0 && (
              <pre className="rl-log-tail">{data.server.logs.slice(-8).join("\n")}</pre>
            )}
          </div>
        )}
      </div>

      <div className="rl-kpi-grid">
        <div className="card rl-kpi">
          <div className="rl-kpi-label">模型产物与训练吞吐</div>
          <div className="rl-kpi-val" style={{ color: "#93c5fd" }}>
            {(meta.param_count / 1000).toFixed(1)}k 参数
          </div>
          <div className="rl-kpi-sub">
            ONNX {formatBytes(meta.onnx_bytes)} · {meta.steps_per_sec.toFixed(0)} steps/s ·{" "}
            {(meta.total_env_steps / 1000).toFixed(1)}k 步
          </div>
        </div>

        <div className="card rl-kpi">
          <div className="rl-kpi-label">对阵 RandomAgent 胜率</div>
          <div className="rl-kpi-val" style={{ color: "#4ade80" }}>
            {((latestPt?.vs_random_wr ?? meta.best_vs_random) * 100).toFixed(1)}%
          </div>
          <div className="rl-kpi-sub">
            峰值 {(meta.best_vs_random * 100).toFixed(1)}% · 最新阶段:{" "}
            {STAGE_LABELS[latestPt?.stage ?? "SelfPlay"] ?? latestPt?.stage ?? "-"}
          </div>
        </div>

        <div className="card rl-kpi">
          <div className="rl-kpi-label">对阵 HeuristicAgent 胜率</div>
          <div className="rl-kpi-val" style={{ color: "#fbbf24" }}>
            {(meta.best_vs_heuristic * 100).toFixed(1)}%
          </div>
          <div className="rl-kpi-sub">
            当前最新 {((latestPt?.vs_heuristic_wr ?? 0) * 100).toFixed(1)}% · 综合评分 {meta.best_score.toFixed(3)}
          </div>
        </div>

        <div className="card rl-kpi">
          <div className="rl-kpi-label">S5 + roco-claude 图鉴覆盖</div>
          <div className="rl-kpi-val" style={{ color: "#c084fc" }}>
            {db?.real_stats_pets ?? "-"} / {db?.total_pets ?? "-"}
          </div>
          <div className="rl-kpi-sub">
            真实种族值精灵 · {db?.total_skills ?? "-"} 技能 · {db?.total_learnsets ?? "-"} 可学映射
          </div>
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-title">三阶段课程与自博弈胜率曲线</div>
          <WinRateChart history={data.history} />
        </div>
        <div className="card">
          <div className="card-title">价值损失 (Value Loss) 与策略熵 (Entropy)</div>
          <LossEntropyChart history={data.history} />
        </div>
      </div>

      <div className="card">
        <div className="card-title">
          Rust 竞技场交叉评测排行榜（`arena.exe` 实测 · {data.generated_at ?? meta.updated_at}）
        </div>
        {data.arena_benchmarks.length === 0 ? (
          <div className="rl-empty">暂无竞技场基准数据，请运行 `python rl/export_dashboard_data.py`。</div>
        ) : (
          <table className="rl-table">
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
              {data.arena_benchmarks.map((row, idx) => (
                <tr key={idx}>
                  <td>
                    <b>{row.p1_name}</b>
                  </td>
                  <td>{row.p2_name}</td>
                  <td>
                    <span className="pill">{row.mode}</span>
                  </td>
                  <td>{row.games}</td>
                  <td>
                    <div className="rl-bar-wrap">
                      <div className="rl-bar-track">
                        <div
                          className="rl-bar-fill"
                          style={{
                            width: `${Math.min(100, row.p1_winrate)}%`,
                            background:
                              row.p1_winrate >= 70
                                ? "#22c55e"
                                : row.p1_winrate >= 50
                                ? "#38bdf8"
                                : "#f59e0b",
                          }}
                        />
                      </div>
                      <span style={{ minWidth: 48, textAlign: "right", fontWeight: 700 }}>
                        {row.p1_winrate.toFixed(1)}%
                      </span>
                    </div>
                  </td>
                  <td>{row.avg_turns.toFixed(1)}</td>
                  <td>{row.steps_per_sec.toFixed(0)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      <div className="card">
        <div className="card-title">6v6 真实模拟战报逐回合回放（IS-MCTS / PPO）</div>
        <TraceReplayViewer traces={data.traces} />
      </div>
    </div>
  );
}

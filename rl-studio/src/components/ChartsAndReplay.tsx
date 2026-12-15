import { Component, useEffect, useMemo, useState, type ReactNode } from "react";
import type { BattleTraceRecord, RlHistoryPoint } from "../types";

export class StudioErrorBoundary extends Component<
  { children: ReactNode },
  { error: Error | null }
> {
  constructor(props: { children: ReactNode }) {
    super(props);
    this.state = { error: null };
  }

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div className="card" style={{ borderColor: "#dc2626" }}>
          <div style={{ fontWeight: 800, color: "#dc2626", marginBottom: 6 }}>
            页面渲染异常已安全拦截
          </div>
          <div style={{ fontSize: 13, color: "#374151", marginBottom: 10 }}>
            {this.state.error.message}
          </div>
          <button className="btn primary" onClick={() => this.setState({ error: null })}>
            恢复渲染
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

export function WinRateChart({
  history,
  isRunning = false,
}: {
  history: RlHistoryPoint[];
  isRunning?: boolean;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const w = 600;
  const h = 220;
  const padL = 42;
  const padR = 16;
  const padT = 18;
  const padB = 28;
  const innerW = w - padL - padR;
  const innerH = h - padT - padB;

  const maxUpd = history.length > 0 ? Math.max(...history.map((d) => d.update), 1) : 1;
  const minUpd = history.length > 0 ? Math.min(...history.map((d) => d.update), 0) : 0;
  const span = Math.max(maxUpd - minUpd, 1);

  const xOf = (upd: number) => padL + ((upd - minUpd) / span) * innerW;
  const yOf = (wr: number) => padT + (1 - Math.max(0, Math.min(1, wr))) * innerH;

  const stageBands = useMemo(() => {
    if (history.length === 0) return [];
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
  }, [history, minUpd, span, innerW]);

  if (history.length === 0) {
    return (
      <div className="empty-box">
        {isRunning ? "新一轮训练已启动，等待首个评测节点写入曲线..." : "暂无训练曲线数据。"}
      </div>
    );
  }

  const randPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yOf(p.vs_random_wr).toFixed(1)}`)
    .join(" ");
  const heurPath = history
    .map((p, i) => `${i === 0 ? "M" : "L"} ${xOf(p.update).toFixed(1)} ${yOf(p.vs_heuristic_wr).toFixed(1)}`)
    .join(" ");

  const safeHover = hoverIdx !== null && hoverIdx < history.length ? hoverIdx : null;
  const active = safeHover !== null ? history[safeHover] : history[history.length - 1];

  return (
    <div>
      <div className="chart-legend">
        <span>
          <i className="dot" style={{ background: "#16a34a" }} /> 对阵 RandomAgent
        </span>
        <span>
          <i className="dot" style={{ background: "#2563eb" }} /> 对阵 HeuristicAgent
        </span>
        <span style={{ marginLeft: "auto", color: "#1f2937", fontWeight: 700 }}>
          Upd #{active.update} ({active.stage}) · Rand {(active.vs_random_wr * 100).toFixed(1)}% · Heur{" "}
          {(active.vs_heuristic_wr * 100).toFixed(1)}%
        </span>
      </div>
      <svg viewBox={`0 0 ${w} ${h}`} className="svg-chart">
        {stageBands.map((b, idx) => {
          const fill =
            b.stage === "Random"
              ? "rgba(107, 114, 128, 0.08)"
              : b.stage === "Heuristic"
              ? "rgba(37, 99, 235, 0.07)"
              : "rgba(124, 58, 237, 0.08)";
          return (
            <g key={idx}>
              <rect x={b.x1} y={padT} width={Math.max(0, b.x2 - b.x1)} height={innerH} fill={fill} />
              {b.x2 - b.x1 > 55 && (
                <text x={(b.x1 + b.x2) / 2} y={padT + 12} textAnchor="middle" fontSize="10" fill="#6b7280">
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
              <line x1={padL} y1={y} x2={padL + innerW} y2={y} stroke="#e7decb" strokeDasharray="3 3" />
              <text x={padL - 6} y={y + 3} textAnchor="end" fontSize="10" fill="#6b7280">
                {Math.round(tick * 100)}%
              </text>
            </g>
          );
        })}

        <path d={randPath} fill="none" stroke="#16a34a" strokeWidth="2.4" />
        <path d={heurPath} fill="none" stroke="#2563eb" strokeWidth="2.4" />

        {history.map((p, i) => {
          const cx = xOf(p.update);
          return (
            <g key={`${p.update}-${i}`} onMouseEnter={() => setHoverIdx(i)} onMouseLeave={() => setHoverIdx(null)}>
              <circle cx={cx} cy={yOf(p.vs_random_wr)} r={safeHover === i ? 4.5 : 2.8} fill="#16a34a" />
              <circle cx={cx} cy={yOf(p.vs_heuristic_wr)} r={safeHover === i ? 4.5 : 2.8} fill="#2563eb" />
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

        <text x={padL} y={h - 6} fontSize="10" fill="#6b7280">
          Upd {minUpd}
        </text>
        <text x={padL + innerW} y={h - 6} textAnchor="end" fontSize="10" fill="#6b7280">
          Upd {maxUpd} ({(active.total_steps / 1000).toFixed(1)}k steps)
        </text>
      </svg>
    </div>
  );
}

export function LossEntropyChart({
  history,
  isRunning = false,
}: {
  history: RlHistoryPoint[];
  isRunning?: boolean;
}) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const w = 600;
  const h = 220;
  const padL = 42;
  const padR = 42;
  const padT = 18;
  const padB = 28;
  const innerW = w - padL - padR;
  const innerH = h - padT - padB;

  if (history.length === 0) {
    return (
      <div className="empty-box">
        {isRunning ? "训练进行中，首个评测节点完成后显示收敛曲线..." : "暂无收敛曲线数据。"}
      </div>
    );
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

  const safeHover = hoverIdx !== null && hoverIdx < history.length ? hoverIdx : null;
  const active = safeHover !== null ? history[safeHover] : history[history.length - 1];

  return (
    <div>
      <div className="chart-legend">
        <span>
          <i className="dot" style={{ background: "#d97706" }} /> Value Loss
        </span>
        <span>
          <i className="dot" style={{ background: "#7c3aed" }} /> Policy Entropy
        </span>
        <span style={{ marginLeft: "auto", color: "#1f2937", fontWeight: 700 }}>
          Upd #{active.update} · vLoss {active.value_loss.toFixed(3)} · Entropy {active.entropy.toFixed(3)}
        </span>
      </div>
      <svg viewBox={`0 0 ${w} ${h}`} className="svg-chart">
        {[0, 0.5, 1.0].map((frac) => {
          const y = padT + (1 - frac) * innerH;
          return (
            <g key={frac}>
              <line x1={padL} y1={y} x2={padL + innerW} y2={y} stroke="#e7decb" strokeDasharray="3 3" />
              <text x={padL - 6} y={y + 3} textAnchor="end" fontSize="10" fill="#d97706">
                {(frac * maxLoss).toFixed(2)}
              </text>
              <text x={padL + innerW + 6} y={y + 3} textAnchor="start" fontSize="10" fill="#7c3aed">
                {(frac * maxEnt).toFixed(2)}
              </text>
            </g>
          );
        })}

        <path d={lossPath} fill="none" stroke="#d97706" strokeWidth="2.2" />
        <path d={entPath} fill="none" stroke="#7c3aed" strokeWidth="2.2" />

        {history.map((p, i) => {
          const cx = xOf(p.update);
          return (
            <g key={`${p.update}-${i}`} onMouseEnter={() => setHoverIdx(i)} onMouseLeave={() => setHoverIdx(null)}>
              <circle cx={cx} cy={yLoss(p.value_loss)} r={safeHover === i ? 4.2 : 2.5} fill="#d97706" />
              <circle cx={cx} cy={yEnt(p.entropy)} r={safeHover === i ? 4.2 : 2.5} fill="#7c3aed" />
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

export function TraceReplayViewer({ traces }: { traces: BattleTraceRecord[] }) {
  const [traceIdx, setTraceIdx] = useState(0);
  const [turnIdx, setTurnIdx] = useState(0);
  const [autoPlay, setAutoPlay] = useState(false);

  const safeTraceIdx = traces.length > 0 ? Math.min(traceIdx, traces.length - 1) : 0;
  const trace = traces[safeTraceIdx] ?? null;
  const traceKey = trace
    ? `${trace.title}|${trace.winner}|${trace.total_turns}|${(trace.p1_lineup || []).join(",")}`
    : "";

  useEffect(() => {
    setTurnIdx(0);
    setAutoPlay(false);
  }, [safeTraceIdx, traceKey]);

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
    }, 800);
    return () => window.clearInterval(timer);
  }, [autoPlay, trace]);

  if (!trace || trace.turns.length === 0) {
    return <div className="empty-box">暂无战报录像。</div>;
  }

  const safeTurnIdx = Math.min(turnIdx, trace.turns.length - 1);
  const curTurn = trace.turns[safeTurnIdx];

  return (
    <div>
      {traces.length > 1 && (
        <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginBottom: 10 }}>
          {traces.map((t, i) => (
            <button
              key={`${t.title}-${i}`}
              className={`mode-pill ${safeTraceIdx === i ? "active" : ""}`}
              onClick={() => setTraceIdx(i)}
            >
              {t.title}
            </button>
          ))}
        </div>
      )}

      {(trace.p1_lineup?.length || trace.p2_lineup?.length) ? (
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(auto-fit, minmax(260px, 1fr))",
            gap: 8,
            marginBottom: 10,
            fontSize: 11,
            background: "var(--card-soft)",
            border: "1px solid var(--border)",
            borderRadius: 10,
            padding: "8px 10px",
          }}
        >
          <div>
            <b>P1 [{trace.p1_magic || "愿力强化"}]:</b>{" "}
            {(trace.p1_lineup || []).join(" | ")}
          </div>
          <div>
            <b>P2 [{trace.p2_magic || "愿力强化"}]:</b>{" "}
            {(trace.p2_lineup || []).join(" | ")}
          </div>
        </div>
      ) : null}

      <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 8, marginBottom: 10 }}>
        <span className="pill live">
          胜者: {trace.winner} · 共 {trace.total_turns} 回合
        </span>
        <button
          className="btn sm"
          onClick={() => {
            setAutoPlay(false);
            setTurnIdx((v) => Math.max(0, v - 1));
          }}
        >
          上一回合
        </button>
        <button
          className="btn sm"
          onClick={() => {
            if (safeTurnIdx + 1 >= trace.turns.length) setTurnIdx(0);
            setAutoPlay((p) => !p);
          }}
        >
          {autoPlay ? "暂停" : "自动播放"}
        </button>
        <button
          className="btn sm"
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
          value={safeTurnIdx}
          onChange={(e) => {
            setAutoPlay(false);
            setTurnIdx(Number(e.target.value));
          }}
          style={{ flex: 1, minWidth: 120 }}
        />
        <span style={{ fontSize: 12, color: "var(--muted)", fontWeight: 700 }}>
          Turn {curTurn.turn} / {trace.turns.length}
        </span>
      </div>

      <div className="trace-box">
        {curTurn.events.map((ev, i) => (
          <div key={i} className={`trace-line ${classifyEvent(ev)}`}>
            {ev}
          </div>
        ))}
      </div>
    </div>
  );
}

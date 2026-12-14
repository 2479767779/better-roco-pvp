import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AnalysisPayload, HudStatusPayload } from "./types";

export function HudOverlay() {
  const [status, setStatus] = useState<HudStatusPayload>({
    active: true,
    window_found: false,
    window_title: "",
    width: 0,
    height: 0,
  });
  const [payload, setPayload] = useState<AnalysisPayload | null>(null);

  useEffect(() => {
    invoke<[HudStatusPayload, AnalysisPayload | null]>("get_hud_state")
      .then(([st, pl]) => {
        setStatus(st);
        if (pl) setPayload(pl);
      })
      .catch(() => {});

    const unlistenBattle = listen<AnalysisPayload>("battle-update", (ev) => {
      setPayload(ev.payload);
    });
    const unlistenStatus = listen<HudStatusPayload>("hud-status", (ev) => {
      setStatus(ev.payload);
    });
    return () => {
      unlistenBattle.then((fn) => fn());
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  const scene = payload?.state.scene ?? "Overworld";
  const advice = payload?.advice;
  const skillBadges =
    payload?.hud_badges.filter((b) => b.kind === "skill") ?? [];

  let topTitle = "🟢 Better Roco PVP v0.6 · 透明识别框运行中";
  let topDetail = status.window_found
    ? `已锁定 [${status.window_title}] (${status.width}x${status.height}) · 等待进入选首发或战斗画面`
    : "正在寻找游戏窗口（可切回游戏界面，进入战斗后自动展开战术建议）";

  if (payload && scene === "LeadSelection") {
    topTitle = "🔍 选首发阶段 · 自动识队与HP反推天分";
    const slotDesc = payload.state.auto_team_slots?.length
      ? payload.state.auto_team_slots
          .map((s) => (s.hp_max ? `${s.pet_name}(${s.hp_max})` : s.pet_name))
          .join(" / ")
      : payload.state.auto_team_pets.join(" / ");
    topDetail = slotDesc
      ? `已识别本局阵容: ${slotDesc}`
      : "正在扫描左侧 6 只出战精灵...";
  } else if (payload && scene === "BattleAnimation") {
    const latest = payload.recent_events[0]?.raw_text;
    topTitle = advice?.sim_advice
      ? `📝 自动记牌 · 实时胜率 ${advice.sim_advice.winrate_pct}%`
      : "📝 动画播报期 · 自动记牌中";
    topDetail = latest || "正在监听双方出招与换宠播报...";
  } else if (payload && scene === "BattleTurnReady" && advice) {
    topTitle = advice.sim_advice
      ? `⚔️ 实时胜率 ${advice.sim_advice.winrate_pct}% · ${advice.self_name} vs ${advice.enemy_name}`
      : `⚔️ ${advice.self_name} vs ${advice.enemy_name}`;
    topDetail = `${payload.state.enemy_defense_on_cd ? "[敌方防御CD空窗] " : ""}${advice.summary}`;
  }

  const showDock =
    payload &&
    advice &&
    (scene === "BattleTurnReady" || scene === "BattleAnimation");

  return (
    <div className="hud-root-layer">
      <div className="hud-frame-corners">
        <span className="hud-corner tl" />
        <span className="hud-corner tr" />
        <span className="hud-corner bl" />
        <span className="hud-corner br" />
      </div>

      <div className="hud-topbar">
        <div className="hud-topbar-title">{topTitle}</div>
        <div className="hud-topbar-detail">{topDetail}</div>
      </div>

      {scene === "BattleTurnReady" &&
        skillBadges.map((b) => (
          <div
            key={b.id}
            className={`hud-badge ${b.kind} ${b.accent}`}
            style={{
              left: `${b.x * 100}%`,
              top: `${b.y * 100}%`,
            }}
          >
            <div className="hud-badge-title">{b.title}</div>
            <div className="hud-badge-detail">{b.detail}</div>
          </div>
        ))}

      {showDock && advice && (
        <div
          className="hud-tactical-dock"
          style={{ opacity: scene === "BattleAnimation" ? 0.65 : 1 }}
        >
          <div className="hud-dock-head">
            <span>{advice.speed_comparison}</span>
          </div>

          {advice.sim_advice && advice.sim_advice.top_actions.length > 0 && (
            <div className="hud-dock-section">
              <div style={{ color: "#7dd3fc", fontWeight: 700, marginBottom: 2 }}>
                MCTS/AI 推荐 ({advice.sim_advice.winrate_pct}% 胜率)
              </div>
              {advice.sim_advice.top_actions.map((act, idx) => (
                <div key={idx}>
                  #{idx + 1} {act.label} · 占比 {act.visit_pct}% (胜率 {act.winrate_pct}%)
                </div>
              ))}
            </div>
          )}

          {advice.kill_line && (
            <div className="hud-dock-section">
              <b style={{ color: "#f8fafc" }}>逆向斩杀线：</b>
              物攻显示威力 ≥{" "}
              <b style={{ color: "#4ade80" }}>{advice.kill_line.enemy_phys_power_needed}</b>
              {" / "}魔攻 ≥{" "}
              <b style={{ color: "#4ade80" }}>{advice.kill_line.enemy_magic_power_needed}</b>
            </div>
          )}

          {advice.wish_impact && (
            <div className="hud-dock-section">
              <b style={{ color: "#f8fafc" }}>
                愿力({advice.wish_impact.bloodline}·{advice.wish_impact.type_mult}x)：
              </b>
              {advice.wish_impact.base_min_pct}~{advice.wish_impact.base_max_pct}% | 应对状态{" "}
              <b style={{ color: advice.wish_impact.counter_can_ko ? "#4ade80" : "#fbbf24" }}>
                {advice.wish_impact.counter_min_pct}~{advice.wish_impact.counter_max_pct}%
              </b>
            </div>
          )}

          {advice.tactical_notes && advice.tactical_notes.length > 0 && (
            <div className="hud-dock-section" style={{ color: "#fbbf24" }}>
              ★ {advice.tactical_notes[0]}
            </div>
          )}

          {advice.switch_recommendations.length > 0 && (
            <div className="hud-dock-section">
              <b style={{ color: "#93c5fd" }}>
                换宠联防首推：{advice.switch_recommendations[0].pet_name}
              </b>
              <div>{advice.switch_recommendations[0].reason}</div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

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
  const selfAlive = Math.max(0, 6 - (payload?.state.self_fainted_count ?? 0));
  const enemyAlive = Math.max(0, 6 - (payload?.state.enemy_fainted_count ?? 0));
  const speedPopupLocked = Boolean(payload?.state.speed_compare);

  let topTitle = "🟢 Better Roco PVP v0.7 · 透明识别框运行中";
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
  } else if (payload && scene === "ForcedSwitch" && advice) {
    topTitle = `💀 我方 [${advice.self_name}] 已阵亡 · 请强制换宠 (${selfAlive}v${enemyAlive})`;
    topDetail = advice.summary;
  } else if (payload && scene === "EnemyFainted" && advice) {
    topTitle = `💀 敌方 [${advice.enemy_name}] 已阵亡 · 等待对方换宠 (${selfAlive}v${enemyAlive})`;
    topDetail = advice.summary;
  } else if (payload && scene === "SwitchMenu" && advice) {
    topTitle = `🔄 换宠联防选宠中 · ${selfAlive}v${enemyAlive} · ${advice.self_name} vs ${advice.enemy_name}`;
    topDetail = advice.summary;
  } else if (payload && scene === "BattleAnimation") {
    const latest = payload.recent_events[0]?.raw_text;
    topTitle = speedPopupLocked
      ? `⚡ 已锁定速度对比 · ${advice?.self_name || "我方"} vs ${advice?.enemy_name || "敌方"} (${selfAlive}v${enemyAlive})`
      : advice?.sim_advice
      ? `📝 自动记牌 · ${selfAlive}v${enemyAlive} · 实时胜率 ${advice.sim_advice.winrate_pct}%`
      : `📝 动画播报期 · ${selfAlive}v${enemyAlive} · 自动记牌中`;
    topDetail = speedPopupLocked
      ? advice?.speed_comparison || "⚡ 已自动读取「速度对比」并锁定本局实测速度"
      : latest || "正在监听双方出招与换宠播报...";
  } else if (payload && scene === "BattleTurnReady" && advice) {
    topTitle = advice.sim_advice
      ? `⚔️ ${selfAlive}v${enemyAlive} · 实时胜率 ${advice.sim_advice.winrate_pct}% · ${advice.self_name} vs ${advice.enemy_name}`
      : `⚔️ ${selfAlive}v${enemyAlive} · ${advice.self_name} vs ${advice.enemy_name}`;
    topDetail = `${payload.state.enemy_defense_on_cd ? "[敌方防御CD空窗] " : ""}${advice.summary}`;
  }

  const showDock =
    payload &&
    advice &&
    (scene === "BattleTurnReady" ||
      scene === "BattleAnimation" ||
      scene === "SwitchMenu" ||
      scene === "ForcedSwitch" ||
      scene === "EnemyFainted");

  const isSwitchFocused = scene === "ForcedSwitch" || scene === "SwitchMenu";
  const aliveRevealedEnemies = (payload?.state.enemy_revealed_pets ?? []).filter(
    (p) => !(payload?.state.enemy_fainted_pets ?? []).includes(p)
  );
  const topSwitchList = advice?.switch_recommendations.slice(0, 3) ?? [];

  return (
    <div className="hud-root-layer">
      <div className="hud-frame-corners">
        <span className="hud-corner tl" />
        <span className="hud-corner tr" />
        <span className="hud-corner bl" />
        <span className="hud-corner br" />
      </div>

      <div
        className="hud-topbar"
        style={
          scene === "ForcedSwitch"
            ? { borderColor: "rgba(239, 68, 68, 0.85)" }
            : speedPopupLocked
            ? { borderColor: "rgba(34, 197, 94, 0.85)" }
            : undefined
        }
      >
        <div
          className="hud-topbar-title"
          style={scene === "ForcedSwitch" ? { color: "#fca5a5" } : undefined}
        >
          {topTitle}
        </div>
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
          style={{
            opacity: scene === "BattleAnimation" && !speedPopupLocked ? 0.65 : 1,
          }}
        >
          <div className="hud-dock-head">
            <span>{advice.speed_comparison}</span>
            <span style={{ fontSize: 11, color: "#93c5fd", flexShrink: 0, marginLeft: 6 }}>
              {selfAlive}v{enemyAlive}
            </span>
          </div>

          {speedPopupLocked && (
            <div className="hud-dock-section" style={{ color: "#4ade80" }}>
              ⚡ 已自动读取「速度对比」并锁定本局实测速度
            </div>
          )}

          {scene === "EnemyFainted" && (
            <div className="hud-dock-section">
              <div style={{ color: "#fbbf24", fontWeight: 700, marginBottom: 2 }}>
                💀 敌方 [{advice.enemy_name}] 已阵亡（剩 {enemyAlive}/6）
              </div>
              <div>
                敌方已揭露仍存活：{aliveRevealedEnemies.join("、") || "暂未揭露其余精灵"}
              </div>
            </div>
          )}

          {isSwitchFocused && (
            <div className="hud-dock-section">
              <div
                style={{
                  color: scene === "ForcedSwitch" ? "#fca5a5" : "#93c5fd",
                  fontWeight: 700,
                  marginBottom: 3,
                }}
              >
                {scene === "ForcedSwitch"
                  ? "💀 我方阵亡 · 存活替补强制换宠排行"
                  : "🔄 存活替补联防换宠排行"}
              </div>
              {topSwitchList.length === 0 ? (
                <div style={{ color: "#94a3b8" }}>暂无已识别的存活替补（可回控制台核对阵容）</div>
              ) : (
                topSwitchList.map((sw, idx) => (
                  <div key={sw.pet_name} style={{ marginBottom: 3 }}>
                    <b style={{ color: idx === 0 ? "#4ade80" : "#e2e8f0" }}>
                      #{idx + 1} {sw.pet_name}
                    </b>{" "}
                    <span style={{ color: "#94a3b8" }}>
                      ({sw.types.join("/")} · 速{sw.speed_est})
                    </span>
                    <div style={{ color: "#cbd5e1", fontSize: 10 }}>{sw.reason}</div>
                  </div>
                ))
              )}
            </div>
          )}

          {scene !== "EnemyFainted" &&
            advice.sim_advice &&
            advice.sim_advice.top_actions.length > 0 && (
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

          {scene !== "EnemyFainted" && !isSwitchFocused && advice.kill_line && (
            <div className="hud-dock-section">
              <b style={{ color: "#f8fafc" }}>逆向斩杀线：</b>
              物攻显示威力 ≥{" "}
              <b style={{ color: "#4ade80" }}>{advice.kill_line.enemy_phys_power_needed}</b>
              {" / "}魔攻 ≥{" "}
              <b style={{ color: "#4ade80" }}>{advice.kill_line.enemy_magic_power_needed}</b>
            </div>
          )}

          {scene !== "EnemyFainted" && !isSwitchFocused && advice.wish_impact && (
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

          {!isSwitchFocused && advice.switch_recommendations.length > 0 && (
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

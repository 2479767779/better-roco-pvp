import type { TeamPreset, TeamSlotSpec } from "../types";

interface LineupCardProps {
  side: "P1" | "P2";
  isRandomMode: boolean;
  onToggleRandom: (random: boolean) => void;
  team: TeamSlotSpec[];
  magic: "愿力强化" | "进化之力";
  presets: TeamPreset[];
  bossMap: Record<string, string>;
  onChangeMagic: (magic: "愿力强化" | "进化之力") => void;
  onClickSlot: (index: number) => void;
  onClearSlot: (index: number) => void;
  onFillRandom: () => void;
  onAddBossPet: () => void;
  onImportPreset: (presetId: string) => void;
  onSavePreset: () => void;
}

export function LineupCard({
  side,
  isRandomMode,
  onToggleRandom,
  team,
  magic,
  presets,
  bossMap,
  onChangeMagic,
  onClickSlot,
  onClearSlot,
  onFillRandom,
  onAddBossPet,
  onImportPreset,
  onSavePreset,
}: LineupCardProps) {
  const filledCount = team.length;
  const hasBossPet = team.some((s) => Boolean(bossMap[s.pet_name]));
  const missingBossForEvo = !isRandomMode && magic === "进化之力" && !hasBossPet;

  return (
    <div className="card">
      <div className="lineup-head">
        <div>
          <div className="eyebrow">{side} LINEUP</div>
          <div className="lineup-title">
            {isRandomMode
              ? `${side} 全随机 6 宠（主训练模式）`
              : filledCount > 0
              ? `${side} 已编排 ${filledCount} / 6 宠`
              : `${side} 未选择阵容`}
          </div>
        </div>

        <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
          <button
            className={`mode-pill ${isRandomMode ? "active" : ""}`}
            onClick={() => onToggleRandom(!isRandomMode)}
          >
            {isRandomMode ? "全随机中（点此自定义）" : "自定义编辑中"}
          </button>

          <select
            className="select"
            value=""
            onChange={(e) => {
              if (e.target.value) onImportPreset(e.target.value);
            }}
          >
            <option value="">导入阵容预设...</option>
            {presets.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({p.team.length}宠)
              </option>
            ))}
          </select>

          <button className="btn sm" onClick={onFillRandom}>
            随机 6 宠
          </button>

          {!isRandomMode && filledCount > 0 && (
            <button className="btn sm" onClick={onSavePreset}>
              存为预设
            </button>
          )}
        </div>
      </div>

      <div className="magic-row">
        <span style={{ fontSize: 12, color: "var(--muted)", fontWeight: 700 }}>队伍魔法</span>
        {(["愿力强化", "进化之力"] as const).map((m) => (
          <button
            key={m}
            className={`magic-btn ${magic === m ? "active" : ""}`}
            onClick={() => onChangeMagic(m)}
          >
            {m === "愿力强化" ? "✨ 愿力强化 (2次愿力冲击 · 应对+150%)" : "🧬 进化之力 (首领血脉超进化)"}
          </button>
        ))}
      </div>

      {isRandomMode && (
        <div style={{ fontSize: 11, color: "var(--muted)", marginBottom: 10 }}>
          全随机 6v6 将自动 50% / 50% 随机抽选「愿力强化」与「进化之力」，抽到进化之力时必保底 ≥1 只可首领化精灵。
        </div>
      )}

      {missingBossForEvo && (
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 8,
            padding: "8px 10px",
            marginBottom: 10,
            borderRadius: 10,
            background: "#fef3c7",
            border: "1px solid #f59e0b",
            color: "#92400e",
            fontSize: 12,
          }}
        >
          <span>
            ⚠️ <b>进化之力</b>需要队内至少包含 1 只可首领化精灵（当前未包含，开战时会自动回退为愿力强化）
          </span>
          <button className="btn sm primary" onClick={onAddBossPet}>
            + 随机放入 1 只可首领化精灵
          </button>
        </div>
      )}

      <div className="slots-6">
        {Array.from({ length: 6 }).map((_, idx) => {
          if (isRandomMode) {
            return (
              <div
                key={idx}
                className="slot-card random-mask"
                onClick={() => {
                  onToggleRandom(false);
                  onClickSlot(idx);
                }}
                title="当前为全随机，点击切换为自定义选宠"
              >
                <span style={{ fontSize: 18 }}>🎲</span>
                <span style={{ fontSize: 11, fontWeight: 700 }}>随机 {idx + 1}</span>
                <span style={{ fontSize: 10 }}>点此手动挑选</span>
              </div>
            );
          }

          const slot = team[idx];
          if (!slot) {
            return (
              <div key={idx} className="slot-card" onClick={() => onClickSlot(idx)}>
                <span style={{ fontSize: 18, color: "var(--muted)" }}>+</span>
                <span className="slot-num">{idx + 1}</span>
              </div>
            );
          }

          return (
            <div key={idx} className="slot-card filled" onClick={() => onClickSlot(idx)}>
              <button
                className="slot-clear"
                title="清空该槽位"
                onClick={(e) => {
                  e.stopPropagation();
                  onClearSlot(idx);
                }}
              >
                ×
              </button>
              <span className="slot-num">#{idx + 1} · {slot.nature}</span>
              <span className="slot-pet-name">
                {bossMap[slot.pet_name] ? "👑 " : ""}
                {slot.pet_name}
              </span>
              {slot.bloodline && <span className="type-badge">{slot.bloodline}</span>}
              <div className="slot-skills">
                {slot.skills.slice(0, 4).map((sk) => (
                  <span key={sk} className="slot-skill-tag">
                    {sk}
                  </span>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

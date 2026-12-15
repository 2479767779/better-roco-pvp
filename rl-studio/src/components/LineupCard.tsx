import type { TeamPreset, TeamSlotSpec } from "../types";

interface LineupCardProps {
  side: "P1" | "P2";
  isRandomMode: boolean;
  onToggleRandom: (random: boolean) => void;
  team: TeamSlotSpec[];
  magic: "愿力强化" | "进化之力";
  presets: TeamPreset[];
  onChangeMagic: (magic: "愿力强化" | "进化之力") => void;
  onClickSlot: (index: number) => void;
  onClearSlot: (index: number) => void;
  onFillRandom: () => void;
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
  onChangeMagic,
  onClickSlot,
  onClearSlot,
  onFillRandom,
  onImportPreset,
  onSavePreset,
}: LineupCardProps) {
  const filledCount = team.length;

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
            {m === "愿力强化" ? "✨ 愿力强化 (2次愿力冲击 · 应对+150%)" : "🧬 进化之力 (首发血脉强化)"}
          </button>
        ))}
      </div>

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
              <span className="slot-pet-name">{slot.pet_name}</span>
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

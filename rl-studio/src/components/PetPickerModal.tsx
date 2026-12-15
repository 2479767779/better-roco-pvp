import { useMemo, useState } from "react";
import type { CatalogData, CatalogPet, TeamSlotSpec } from "../types";

const IV_OPTIONS = [
  { key: "hp", label: "生命" },
  { key: "atk", label: "物攻" },
  { key: "matk", label: "魔攻" },
  { key: "def", label: "物防" },
  { key: "mdef", label: "魔防" },
  { key: "spd", label: "速度" },
];

interface PetPickerModalProps {
  catalog: CatalogData;
  sideLabel: string;
  slotIndex: number;
  initialSlot: TeamSlotSpec | null;
  onClose: () => void;
  onConfirm: (spec: TeamSlotSpec) => void;
}

export function PetPickerModal({
  catalog,
  sideLabel,
  slotIndex,
  initialSlot,
  onClose,
  onConfirm,
}: PetPickerModalProps) {
  const [query, setQuery] = useState("");
  const [typeFilter, setTypeFilter] = useState("全部");
  const [bossOnly, setBossOnly] = useState(false);

  const defaultPet = useMemo(() => {
    if (initialSlot) {
      return catalog.pets.find((p) => p.name === initialSlot.pet_name) ?? catalog.pets[0];
    }
    return catalog.pets[0];
  }, [catalog.pets, initialSlot]);

  const [selectedName, setSelectedName] = useState<string>(defaultPet?.name ?? "");
  const [nature, setNature] = useState<string>(initialSlot?.nature || "胆小");
  const [ivs, setIvs] = useState<string[]>(
    initialSlot?.ivs?.length ? initialSlot.ivs.slice(0, 3) : ["hp", "matk", "spd"]
  );
  const [bloodline, setBloodline] = useState<string>(
    initialSlot?.bloodline || defaultPet?.types?.[0] || "普通"
  );
  const [skills, setSkills] = useState<string[]>(
    initialSlot?.skills?.length ? initialSlot.skills.slice(0, 4) : defaultPet?.default_skills?.slice(0, 4) ?? []
  );

  const allTypes = useMemo(() => {
    const s = new Set<string>();
    for (const p of catalog.pets) {
      for (const t of p.types) s.add(t);
    }
    return ["全部", ...Array.from(s)];
  }, [catalog.pets]);

  const filteredPets = useMemo(() => {
    const q = query.trim().toLowerCase();
    return catalog.pets
      .filter((p) => {
        if (bossOnly && !p.can_boss_evolve) return false;
        if (typeFilter !== "全部" && !p.types.includes(typeFilter)) return false;
        if (!q) return true;
        return p.name.toLowerCase().includes(q) || p.types.some((t) => t.toLowerCase().includes(q));
      })
      .slice(0, 120);
  }, [catalog.pets, query, typeFilter, bossOnly]);

  const activePet: CatalogPet | undefined = useMemo(
    () => catalog.pets.find((p) => p.name === selectedName) ?? defaultPet,
    [catalog.pets, selectedName, defaultPet]
  );

  function handleSelectPet(pet: CatalogPet) {
    setSelectedName(pet.name);
    setBloodline(pet.types[0] || "普通");
    setSkills(pet.default_skills.slice(0, 4));
  }

  function toggleIv(key: string) {
    if (ivs.includes(key)) {
      if (ivs.length > 1) setIvs(ivs.filter((k) => k !== key));
    } else if (ivs.length < 3) {
      setIvs([...ivs, key]);
    }
  }

  function toggleSkill(skillName: string) {
    if (skills.includes(skillName)) {
      setSkills(skills.filter((s) => s !== skillName));
    } else if (skills.length < 4) {
      setSkills([...skills, skillName]);
    } else {
      setSkills([...skills.slice(1), skillName]);
    }
  }

  function handleSave() {
    if (!activePet) return;
    const filledSkills =
      skills.length >= 4
        ? skills.slice(0, 4)
        : [
            ...skills,
            ...activePet.default_skills.filter((s) => !skills.includes(s)),
          ].slice(0, 4);
    onConfirm({
      pet_name: activePet.name,
      nature,
      ivs: ivs.length ? ivs : ["hp", "matk", "spd"],
      skills: filledSkills,
      bloodline: bloodline || activePet.types[0] || "普通",
    });
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-panel" onClick={(e) => e.stopPropagation()}>
        <div className="modal-head">
          <div style={{ fontWeight: 800, fontSize: 15 }}>
            编辑 {sideLabel} · 槽位 #{slotIndex + 1} 精灵与配招
          </div>
          <button className="btn sm" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="modal-body">
          <div className="modal-left">
            <input
              className="input"
              placeholder="搜索精灵名或属性（如 鸭吉吉 / 火）"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <select
              className="select"
              value={typeFilter}
              onChange={(e) => setTypeFilter(e.target.value)}
            >
              {allTypes.map((t) => (
                <option key={t} value={t}>
                  属性筛选: {t}
                </option>
              ))}
            </select>
            <label style={{ fontSize: 12, display: "flex", alignItems: "center", gap: 6, cursor: "pointer", fontWeight: 600, color: "#92400e" }}>
              <input type="checkbox" checked={bossOnly} onChange={(e) => setBossOnly(e.target.checked)} />
              👑 仅看可首领化精灵（支持进化之力）
            </label>
            <div style={{ fontSize: 11, color: "var(--muted)" }}>
              显示前 {filteredPets.length} 只（共 {catalog.pets.length} 只图鉴精灵）
            </div>
            <div className="pet-list">
              {filteredPets.map((p) => (
                <button
                  key={p.name}
                  className={`pet-item ${activePet?.name === p.name ? "active" : ""}`}
                  onClick={() => handleSelectPet(p)}
                >
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
                    <b>
                      {p.can_boss_evolve ? "👑 " : ""}
                      {p.name}
                    </b>
                    <span style={{ fontSize: 11, color: "var(--muted)" }}>种族 {p.total}</span>
                  </div>
                  <div style={{ display: "flex", gap: 4, alignItems: "center", flexWrap: "wrap" }}>
                    {p.types.map((t) => (
                      <span key={t} className="type-badge">
                        {t}
                      </span>
                    ))}
                    <span style={{ fontSize: 10, color: "var(--muted)", marginLeft: "auto" }}>
                      可学 {p.learnset.length} 招
                    </span>
                  </div>
                </button>
              ))}
            </div>
          </div>

          <div className="modal-right">
            {activePet ? (
              <>
                <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 8 }}>
                  <div style={{ fontSize: 18, fontWeight: 800 }}>{activePet.name}</div>
                  {activePet.types.map((t) => (
                    <span key={t} className="type-badge">
                      {t}
                    </span>
                  ))}
                  {activePet.can_boss_evolve && (
                    <span className="pill warn">
                      👑 可首领化{activePet.boss_form ? ` → ${activePet.boss_form}` : "（首领形态）"}
                    </span>
                  )}
                  {activePet.traits.length > 0 && (
                    <span className="pill">特性: {activePet.traits.join(" / ")}</span>
                  )}
                </div>

                <div style={{ display: "flex", gap: 10, flexWrap: "wrap", fontSize: 12, color: "#4b5563" }}>
                  <span>HP {activePet.hp}</span>
                  <span>物攻 {activePet.atk}</span>
                  <span>魔攻 {activePet.matk}</span>
                  <span>物防 {activePet.def}</span>
                  <span>魔防 {activePet.mdef}</span>
                  <span>速度 {activePet.spd}</span>
                </div>

                <div style={{ display: "flex", flexWrap: "wrap", gap: 12, alignItems: "center" }}>
                  <label style={{ fontSize: 12, display: "flex", alignItems: "center", gap: 6 }}>
                    <b>性格:</b>
                    <select
                      className="select"
                      value={nature}
                      onChange={(e) => setNature(e.target.value)}
                    >
                      {catalog.natures.map((n) => (
                        <option key={n} value={n}>
                          {n}
                        </option>
                      ))}
                    </select>
                  </label>

                  <label style={{ fontSize: 12, display: "flex", alignItems: "center", gap: 6 }}>
                    <b>血脉属性:</b>
                    <input
                      className="input"
                      style={{ width: 80 }}
                      value={bloodline}
                      onChange={(e) => setBloodline(e.target.value)}
                    />
                  </label>
                </div>

                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, marginBottom: 6 }}>
                    3 项个体值倾向 ({ivs.length}/3):
                  </div>
                  <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                    {IV_OPTIONS.map((opt) => (
                      <button
                        key={opt.key}
                        className={`mode-pill ${ivs.includes(opt.key) ? "active" : ""}`}
                        onClick={() => toggleIv(opt.key)}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 6 }}>
                    <span style={{ fontSize: 12, fontWeight: 700 }}>
                      已选技能 ({skills.length}/4): {skills.join(" / ") || "未选"}
                    </span>
                    <button
                      className="btn sm"
                      onClick={() => setSkills(activePet.default_skills.slice(0, 4))}
                    >
                      自动推荐 4 招
                    </button>
                  </div>

                  <div className="skill-grid">
                    {(activePet.learnset.length > 0 ? activePet.learnset : activePet.default_skills).map(
                      (sname) => {
                        const sk = catalog.skills[sname];
                        const picked = skills.includes(sname);
                        return (
                          <button
                            key={sname}
                            className={`skill-choice ${picked ? "selected" : ""}`}
                            onClick={() => toggleSkill(sname)}
                          >
                            <div style={{ display: "flex", justifyContent: "space-between" }}>
                              <b>{sname}</b>
                              <span style={{ fontSize: 11, color: "var(--muted)" }}>
                                {sk ? `${sk.type}·${sk.category}` : "-"}
                              </span>
                            </div>
                            <div style={{ fontSize: 11, color: "var(--muted)", marginTop: 2 }}>
                              {sk
                                ? `能耗 ${sk.cost} · 威力 ${sk.power ?? "-"} · ${sk.effect_summary.slice(0, 26)}`
                                : "图鉴技能"}
                            </div>
                          </button>
                        );
                      }
                    )}
                  </div>
                </div>

                <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: "auto" }}>
                  <button className="btn" onClick={onClose}>
                    取消
                  </button>
                  <button className="btn primary" onClick={handleSave}>
                    确认放入槽位 #{slotIndex + 1}
                  </button>
                </div>
              </>
            ) : (
              <div className="empty-box">未加载到图鉴精灵</div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

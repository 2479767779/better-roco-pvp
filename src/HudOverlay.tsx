import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AnalysisPayload } from "./types";

export function HudOverlay() {
  const [payload, setPayload] = useState<AnalysisPayload | null>(null);

  useEffect(() => {
    const unlisten = listen<AnalysisPayload>("battle-update", (ev) => {
      setPayload(ev.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  if (!payload || payload.state.scene === "Overworld" || payload.hud_badges.length === 0) {
    return null;
  }

  return (
    <div
      style={{
        position: "fixed",
        inset: 0,
        pointerEvents: "none",
        background: "transparent",
      }}
    >
      {payload.hud_badges.map((b) => (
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
    </div>
  );
}

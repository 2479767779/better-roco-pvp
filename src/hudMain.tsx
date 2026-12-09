import React from "react";
import ReactDOM from "react-dom/client";
import { HudOverlay } from "./HudOverlay";
import "./styles.css";

ReactDOM.createRoot(document.getElementById("hud-root")!).render(
  <React.StrictMode>
    <HudOverlay />
  </React.StrictMode>
);

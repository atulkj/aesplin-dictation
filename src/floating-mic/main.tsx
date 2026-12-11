import React from "react";
import ReactDOM from "react-dom/client";
import "./floating-mic.css";
import { FloatingMic } from "./FloatingMic";

// It floats over other apps: no webview right-click menu (kept in dev).
if (import.meta.env.PROD) {
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <FloatingMic />
  </React.StrictMode>,
);

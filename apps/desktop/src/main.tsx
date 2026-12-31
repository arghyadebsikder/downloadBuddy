import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { FinishedView } from "./components/FinishedView";
import "@fontsource-variable/figtree";
import "./styles/tokens.css";
import "./styles/app.css";

/** The small "download finished" window is the same app, drawn differently. */
const label = (() => { try { return getCurrentWindow().label; } catch { return "main"; } })();

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{label === "finished" ? <FinishedView /> : <App />}</React.StrictMode>,
);

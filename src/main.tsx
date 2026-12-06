import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { InstancesWindow } from "./components/InstancesWindow";
import { LogsWindow } from "./components/LogsWindow";
import "./styles.css";

function windowLabel(): string | null {
  try {
    return getCurrentWindow().label;
  } catch {
    // plain browser (vite preview) has no tauri window
    return null;
  }
}

const label = windowLabel();
const profileId = label?.startsWith("logs-") ? label.slice("logs-".length) : null;

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {profileId ? (
      <LogsWindow profileId={profileId} />
    ) : label === "instances" ? (
      <InstancesWindow />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);

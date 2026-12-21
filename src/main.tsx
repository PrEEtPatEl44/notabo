import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { DetectedPrompt } from "./components/DetectedPrompt";
import { EndingPrompt } from "./components/EndingPrompt";
import { ReminderPrompt } from "./components/ReminderPrompt";
import { Overlay } from "./components/Overlay";
import "./styles/app.css";

async function start() {
  // Browser-only runs (Playwright, `pnpm dev:mock`) fake the Rust side.
  if (import.meta.env.VITE_MOCK_BACKEND) {
    const { install } = await import("./dev/mockBackend");
    install();
  }
  // The small windows Rust opens (detect.rs, overlay.rs, reminder.rs) are this page too.
  const Popup = { "#detected": DetectedPrompt, "#ending": EndingPrompt, "#overlay": Overlay, "#reminder": ReminderPrompt }[location.hash];
  if (Popup) document.documentElement.classList.add("is-popup");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {Popup ? <Popup /> : <App />}
    </React.StrictMode>,
  );
}

void start();

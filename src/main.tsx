import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { DetectedPrompt } from "./components/DetectedPrompt";
import { EndingPrompt } from "./components/EndingPrompt";
import "./styles/app.css";

async function start() {
  // Browser-only runs (Playwright, `pnpm dev:mock`) fake the Rust side.
  if (import.meta.env.VITE_MOCK_BACKEND) {
    const { install } = await import("./dev/mockBackend");
    install();
  }
  const popup = location.hash === "#detected" || location.hash === "#ending";
  if (popup) document.documentElement.classList.add("is-popup");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {location.hash === "#detected" ? <DetectedPrompt /> : location.hash === "#ending" ? <EndingPrompt /> : <App />}
    </React.StrictMode>,
  );
}

void start();

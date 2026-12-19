import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { DetectedPrompt } from "./components/DetectedPrompt";
import "./styles/app.css";

async function start() {
  // Browser-only runs (Playwright, `pnpm dev:mock`) fake the Rust side.
  if (import.meta.env.VITE_MOCK_BACKEND) {
    const { install } = await import("./dev/mockBackend");
    install();
  }
  if (location.hash === "#detected") document.documentElement.classList.add("is-popup");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {location.hash === "#detected" ? <DetectedPrompt /> : <App />}
    </React.StrictMode>,
  );
}

void start();

import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { Overlay } from "./components/Overlay";
import "./styles/app.css";

async function start() {
  // Browser-only runs (Playwright, `pnpm dev:mock`) fake the Rust side.
  if (import.meta.env.VITE_MOCK_BACKEND) {
    const { install } = await import("./dev/mockBackend");
    install();
  }
  // The overlay Rust opens (overlay.rs) is this page too.
  const isOverlay = location.hash === "#overlay";
  if (isOverlay) document.documentElement.classList.add("is-overlay");
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      {isOverlay ? <Overlay /> : <App />}
    </React.StrictMode>,
  );
}

void start();

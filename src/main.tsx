import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles/app.css";

async function start() {
  // Browser-only runs (Playwright, `pnpm dev:mock`) fake the Rust side.
  if (import.meta.env.VITE_MOCK_BACKEND) {
    const { install } = await import("./dev/mockBackend");
    install();
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
}

void start();

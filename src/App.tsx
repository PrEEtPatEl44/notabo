import { useState } from "react";
import { Sidebar, type Route } from "./components/Sidebar";
import { HomeIcon } from "./components/icons";
import { HomePage } from "./pages/HomePage";
import { NotePage } from "./pages/NotePage";
import { Placeholder } from "./pages/Placeholder";

export default function App() {
  const [route, setRoute] = useState<Route>("home");
  // The note page is full width, like Granola: no sidebar, a back pill to Home.
  const focus = route === "note";

  return (
    <div className={focus ? "shell shell--focus" : "shell"}>
      {!focus && <Sidebar route={route} onNavigate={setRoute} />}
      <main className="main">
        <div className="main__titlebar" data-tauri-drag-region>
          {focus && (
            <button className="backpill" onClick={() => setRoute("home")} aria-label="Back to Home">
              ‹ <HomeIcon />
            </button>
          )}
        </div>
        {route === "home" && <HomePage onNewNote={() => setRoute("note")} />}
        {route === "note" && <NotePage />}
        {route === "customer-calls" && (
          <Placeholder title="Customer calls" body="External sales and customer calls will be listed here, grouped by company." />
        )}
        {route === "people" && <Placeholder title="People" body="People and companies you meet will appear here." />}
        {route === "recipes" && <Placeholder title="Recipes" body="Saved prompts you can run with / in chat." />}
        {route === "settings" && <Placeholder title="Settings" body="Transcription, AI models, consent message and detection settings." />}
      </main>
    </div>
  );
}

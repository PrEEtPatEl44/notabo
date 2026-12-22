import { useCallback, useEffect, useState } from "react";
import { Sidebar, type Route } from "./components/Sidebar";
import { HomeIcon } from "./components/icons";
import { HomePage } from "./pages/HomePage";
import { NotePage } from "./pages/NotePage";
import { Placeholder } from "./pages/Placeholder";
import { RecipesPage } from "./pages/RecipesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { settingsApi, type AppStatus } from "./lib/settings";
import { store } from "./lib/store";
import { onOpenNote } from "./lib/detect";

export default function App() {
  const [route, setRoute] = useState<Route>("home");
  const [noteId, setNoteId] = useState<string | null>(null);
  // The note just made with New note: it starts transcribing by itself.
  const [startId, setStartId] = useState<string | null>(null);
  // Bumped to ask Home to focus its search box (sidebar Search, ⌘K anywhere).
  const [searchRequest, setSearchRequest] = useState(0);
  const openSearch = useCallback(() => {
    setRoute("home");
    setSearchRequest((n) => n + 1);
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        openSearch();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openSearch]);
  // "Take notes" on a detected call opens its note here.
  useEffect(() => {
    const unlisten = onOpenNote((id) => {
      setNoteId(id);
      setRoute("note");
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);
  // The note page is full width: no sidebar, a back pill to Home.
  const focus = route === "note";
  const [status, setStatus] = useState<AppStatus | null>(null);
  const refreshStatus = useCallback(() => {
    settingsApi.appStatus().then(setStatus, () => setStatus(null));
  }, []);
  useEffect(refreshStatus, [refreshStatus]);

  return (
    <div className={focus ? "shell shell--focus" : "shell"}>
      {!focus && <Sidebar route={route} onNavigate={setRoute} onSearch={openSearch} />}
      <main className="main">
        <div className="main__titlebar" data-tauri-drag-region>
          {focus && (
            <button className="backpill" onClick={() => setRoute("home")} aria-label="Back to Home">
              ‹ <HomeIcon />
            </button>
          )}
        </div>
        {status?.db_error && (
          <div className="banner" role="alert">
            Porridge couldn't open its local database, so notes can't be saved right now. {status.db_error}
          </div>
        )}
        {route === "home" && (
          <HomePage
            onNewNote={async () => {
              const m = await store.createMeeting("New note");
              setStartId(m.id);
              setNoteId(m.id);
              setRoute("note");
            }}
            searchRequest={searchRequest}
            onOpenNote={(id, start) => {
              setStartId(start ? id : null);
              setNoteId(id);
              setRoute("note");
            }}
            serverConnected={status?.server_connected ?? true}
            onOpenSettings={() => setRoute("settings")}
          />
        )}
        {route === "note" && noteId && <NotePage key={noteId} meetingId={noteId} startNow={noteId === startId} />}
        {route === "customer-calls" && (
          <Placeholder title="Customer calls" body="External sales and customer calls will be listed here, grouped by company." />
        )}
        {route === "people" && <Placeholder title="People" body="People and companies you meet will appear here." />}
        {route === "recipes" && <RecipesPage />}
        {route === "settings" && <SettingsPage onChanged={refreshStatus} />}
      </main>
    </div>
  );
}

import { useCallback, useEffect, useState } from "react";
import { CommandMenu } from "./components/CommandMenu";
import { SidebarIcon } from "./components/icons";
import { Sidebar, type Route } from "./components/Sidebar";
import { ChatPage } from "./pages/ChatPage";
import { HomePage } from "./pages/HomePage";
import { NotePage } from "./pages/NotePage";
import { RecipesPage } from "./pages/RecipesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { settingsApi, type AppStatus } from "./lib/settings";
import { store } from "./lib/store";
import type { Place } from "./lib/chat";
import { useLibraryChat } from "./lib/libraryChat";
import { useMeetings } from "./lib/meetings";
import { onOpenNote } from "./lib/detect";

export default function App() {
  const [route, setRoute] = useState<Route>("home");
  const [noteId, setNoteId] = useState<string | null>(null);
  // The note just made with New note: it starts transcribing by itself.
  const [startId, setStartId] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [wide, setWide] = useState(() => localStorage.getItem("sidebar") === "hidden");
  useEffect(() => localStorage.setItem("sidebar", wide ? "hidden" : "shown"), [wide]);
  const meetings = useMeetings();
  const chat = useLibraryChat();
  // The moment an answer pointed at, for the note being opened.
  const [at, setAt] = useState<Place["span"]>(null);

  const openNote = useCallback((id: string, start = false) => {
    setStartId(start ? id : null);
    setAt(null);
    setNoteId(id);
    setRoute("note");
  }, []);
  const openPlace = useCallback(
    (p: Place) => {
      openNote(p.meeting_id);
      setAt(p.span);
    },
    [openNote],
  );
  const newNote = useCallback(async () => {
    const m = await store.createMeeting("New note");
    openNote(m.id, true);
  }, [openNote]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const key = e.key.toLowerCase();
      if (key === "\\") {
        e.preventDefault();
        setWide((w) => !w);
      } else if (key === "k") {
        e.preventDefault();
        setSearching(true);
      } else if (key === "n" && !e.shiftKey && !e.repeat) {
        e.preventDefault();
        setSearching(false);
        void newNote();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [newNote]);
  // "Take notes" on a detected call opens its note here.
  useEffect(() => {
    const unlisten = onOpenNote((id) => {
      openNote(id);
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [openNote]);
  const [status, setStatus] = useState<AppStatus | null>(null);
  const refreshStatus = useCallback(() => {
    settingsApi.appStatus().then(setStatus, () => setStatus(null));
  }, []);
  useEffect(refreshStatus, [refreshStatus]);

  return (
    <div className="shell" data-wide={wide || undefined}>
      <Sidebar
        hidden={wide}
        route={route}
        recording={meetings.recordingId !== null}
        chat={chat}
        onNavigate={setRoute}
        onSearch={() => setSearching(true)}
      />
      {/* One button for both, so it stays put while the sidebar slides. */}
      <button className="iconbtn sidetoggle" aria-label={wide ? "Show sidebar" : "Hide sidebar"} title={`${wide ? "Show" : "Hide"} sidebar (⌘\\)`} onClick={() => setWide(!wide)}>
        <SidebarIcon />
      </button>
      <main className="main">
        {status?.db_error && (
          <div className="alert alert--top" role="alert">
            Notabo couldn't open its local database, so notes can't be saved right now. {status.db_error}
          </div>
        )}
        {route === "home" && (
          <HomePage
            meetings={meetings}
            onNewNote={() => void newNote()}
            onOpenNote={openNote}
            chat={chat}
            onOpenPlace={openPlace}
            onOpenChat={() => setRoute("chat")}
            serverConnected={status?.server_connected ?? true}
            onOpenSettings={() => setRoute("settings")}
          />
        )}
        {route === "note" && noteId && (
          <NotePage key={noteId} meetingId={noteId} startNow={noteId === startId} at={at} onHome={() => setRoute("home")} onOpenNote={openNote} />
        )}
        {route === "chat" && <ChatPage chat={chat} onOpenPlace={openPlace} onOpenRecipes={() => setRoute("recipes")} />}
        {route === "recipes" && <RecipesPage />}
        {route === "settings" && <SettingsPage onChanged={refreshStatus} />}
      </main>
      {searching && (
        <CommandMenu
          meetings={meetings}
          onClose={() => setSearching(false)}
          onNavigate={setRoute}
          onOpenNote={openNote}
          onNewNote={() => void newNote()}
        />
      )}
    </div>
  );
}

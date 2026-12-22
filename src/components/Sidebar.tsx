import type { ReactNode } from "react";
import type { Meetings } from "../lib/meetings";
import { ChatIcon, HomeIcon, Logo, PlusIcon, RecipeIcon, SearchIcon, SettingsIcon, SidebarIcon } from "./icons";

export type Route = "home" | "chat" | "recipes" | "settings" | "note";

const NAV: { route: Route; label: string; icon: ReactNode }[] = [
  { route: "home", label: "Home", icon: <HomeIcon /> },
  { route: "chat", label: "Chat", icon: <ChatIcon /> },
  { route: "recipes", label: "Recipes", icon: <RecipeIcon /> },
  { route: "settings", label: "Settings", icon: <SettingsIcon /> },
];
const RECENT = 12;

export function Sidebar({
  route,
  noteId,
  meetings,
  onNavigate,
  onOpenNote,
  onNewNote,
  onSearch,
  onHide,
}: {
  route: Route;
  noteId: string | null;
  meetings: Meetings;
  onNavigate: (r: Route) => void;
  onOpenNote: (id: string) => void;
  onNewNote: () => void;
  onSearch: () => void;
  onHide: () => void;
}) {
  const recent = meetings.notes?.slice(0, RECENT) ?? [];
  return (
    <aside className="sidebar" data-tauri-drag-region="deep">
      <div className="sidebar__top">
        <button className="iconbtn sidebar__hide" aria-label="Hide sidebar" title="Hide sidebar (⌘\\)" onClick={onHide}>
          <SidebarIcon />
        </button>
        <span className="spacer" />
        <button className="iconbtn" aria-label="Search notes" title="Search (⌘K)" onClick={onSearch}>
          <SearchIcon />
        </button>
        <button className="iconbtn iconbtn--ring" aria-label="New note" title="New note (⌘N)" onClick={onNewNote}>
          <PlusIcon />
        </button>
      </div>
      <div className="brand">
        <Logo />
        Notabo
      </div>
      <nav className="navlist" aria-label="Main">
        {NAV.map((item) => (
          <button
            key={item.route}
            className="nav-item"
            aria-current={route === item.route ? "page" : undefined}
            onClick={() => onNavigate(item.route)}
          >
            {item.icon}
            {item.label}
          </button>
        ))}
      </nav>
      {recent.length > 0 && (
        <>
          <h2 className="sidebar__label">Recent</h2>
          <nav className="navlist navlist--recent" aria-label="Recent notes">
            {recent.map((n) => (
              <button
                key={n.id}
                className="nav-item"
                aria-current={route === "note" && noteId === n.id ? "page" : undefined}
                onClick={() => onOpenNote(n.id)}
              >
                {n.id === meetings.recordingId && <span className="rec-dot" role="img" aria-label="Recording" />}
                <span className="nav-item__text">{n.title || "Untitled"}</span>
              </button>
            ))}
          </nav>
        </>
      )}
    </aside>
  );
}

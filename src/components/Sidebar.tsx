import type { ReactNode } from "react";
import type { Meetings } from "../lib/meetings";
import { HomeIcon, Logo, PlusIcon, RecipeIcon, SearchIcon, SettingsIcon } from "./icons";
import { StatusIcon } from "./StatusIcon";

export type Route = "home" | "recipes" | "settings" | "note";

const NAV: { route: Route; label: string; icon: ReactNode }[] = [
  { route: "home", label: "Home", icon: <HomeIcon /> },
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
}: {
  route: Route;
  noteId: string | null;
  meetings: Meetings;
  onNavigate: (r: Route) => void;
  onOpenNote: (id: string) => void;
  onNewNote: () => void;
  onSearch: () => void;
}) {
  const recent = meetings.notes?.slice(0, RECENT) ?? [];
  return (
    <aside className="sidebar" data-tauri-drag-region="deep">
      <div className="sidebar__top">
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
                <StatusIcon status={n.id === meetings.recordingId ? "recording" : n.ended_at ? "done" : "empty"} />
                <span className="nav-item__text">{n.title || "Untitled"}</span>
              </button>
            ))}
          </nav>
        </>
      )}
    </aside>
  );
}

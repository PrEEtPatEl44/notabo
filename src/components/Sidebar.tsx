import { useEffect, useState, type ReactNode } from "react";
import type { LibraryChat } from "../lib/libraryChat";
import { ChatIcon, ChevronIcon, HomeIcon, Logo, RecipeIcon, SearchIcon, SettingsIcon, SidebarIcon } from "./icons";

export type Route = "home" | "chat" | "recipes" | "settings" | "note";

const RECENT = 8;

export function Sidebar({
  route,
  recording,
  chat,
  onNavigate,
  onSearch,
  onHide,
}: {
  route: Route;
  /** A note is being recorded; Home has it. */
  recording: boolean;
  chat: LibraryChat;
  onNavigate: (r: Route) => void;
  onSearch: () => void;
  onHide: () => void;
}) {
  const [chats, setChats] = useState(() => localStorage.getItem("chats") === "shown");
  useEffect(() => localStorage.setItem("chats", chats ? "shown" : "hidden"), [chats]);
  const recent = chat.saved.slice(0, RECENT);
  // With the list open, the chat on screen is marked there instead.
  const listed = chats && recent.some((c) => c.id === chat.id);
  const item = (to: Route, label: string, icon: ReactNode, extra?: ReactNode) => (
    <button className="nav-item" aria-current={route === to && !(to === "chat" && listed) ? "page" : undefined} onClick={() => onNavigate(to)}>
      {icon}
      {label}
      {extra}
    </button>
  );
  return (
    <aside className="sidebar" data-tauri-drag-region="deep">
      <div className="sidebar__top">
        <span className="spacer" />
        <button className="iconbtn" aria-label="Search notes" title="Search (⌘K)" onClick={onSearch}>
          <SearchIcon />
        </button>
        <button className="iconbtn" aria-label="Hide sidebar" title="Hide sidebar (⌘\\)" onClick={onHide}>
          <SidebarIcon />
        </button>
      </div>
      <div className="brand">
        <Logo />
        Notabo
      </div>
      <nav className="navlist" aria-label="Main">
        {item("home", "Home", <HomeIcon />, recording && <span className="rec-dot" role="img" aria-label="Recording" />)}
        <div className="nav-split">
          {item("chat", "Chat", <ChatIcon />)}
          <button className="iconbtn nav-split__more" aria-label="Recent chats" title="Recent chats" aria-expanded={chats} onClick={() => setChats(!chats)}>
            <ChevronIcon />
          </button>
        </div>
        {chats && (
          <ul className="nav-chats" aria-label="Recent chats">
            {recent.map((c) => (
              <li key={c.id}>
                <button
                  className="nav-item"
                  title={c.title}
                  aria-current={route === "chat" && chat.id === c.id ? "page" : undefined}
                  onClick={() => {
                    if (chat.id !== c.id) chat.open(c.id);
                    onNavigate("chat");
                  }}
                >
                  <span className="nav-item__text">{c.title}</span>
                </button>
              </li>
            ))}
            {recent.length === 0 && <li className="nav-chats__none">No chats yet</li>}
          </ul>
        )}
        {item("recipes", "Recipes", <RecipeIcon />)}
        {item("settings", "Settings", <SettingsIcon />)}
      </nav>
    </aside>
  );
}

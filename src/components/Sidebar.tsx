import type { ReactNode } from "react";
import { BriefcaseIcon, HomeIcon, Logo, PeopleIcon, RecipeIcon, SearchIcon, SettingsIcon } from "./icons";

export type Route = "home" | "customer-calls" | "people" | "recipes" | "settings" | "note";

const NAV: { route: Route; label: string; icon: ReactNode }[] = [
  { route: "home", label: "Home", icon: <HomeIcon /> },
  { route: "customer-calls", label: "Customer calls", icon: <BriefcaseIcon /> },
  { route: "people", label: "People", icon: <PeopleIcon /> },
  { route: "recipes", label: "Recipes", icon: <RecipeIcon /> },
];

export function Sidebar({
  route,
  onNavigate,
  onSearch,
}: {
  route: Route;
  onNavigate: (r: Route) => void;
  onSearch: () => void;
}) {
  return (
    <nav className="sidebar" aria-label="Main" data-tauri-drag-region="deep">
      <div className="brand">
        <Logo />
        Notabo
      </div>
      <button className="sidebar__search" aria-label="Search notes" onClick={onSearch}>
        <SearchIcon />
        <span>Search</span>
        <kbd>⌘K</kbd>
      </button>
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
      <div className="sidebar__spacer" />
      <button
        className="nav-item"
        aria-current={route === "settings" ? "page" : undefined}
        onClick={() => onNavigate("settings")}
      >
        <SettingsIcon />
        Settings
      </button>
    </nav>
  );
}

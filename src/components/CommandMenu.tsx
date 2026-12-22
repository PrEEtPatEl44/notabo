import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { clockTime, dayLabel, type Meetings } from "../lib/meetings";
import { store, type SearchHit } from "../lib/store";
import { HomeIcon, NotesIcon, PlusIcon, RecipeIcon, SearchIcon, SettingsIcon } from "./icons";
import type { Route } from "./Sidebar";

interface Item {
  key: string;
  icon: ReactNode;
  label: string;
  detail?: ReactNode;
  hint?: string;
  run: () => void;
}

/** ⌘K: find anything said or written, or jump somewhere, without the mouse. */
export function CommandMenu({
  meetings,
  onClose,
  onNavigate,
  onOpenNote,
  onNewNote,
}: {
  meetings: Meetings;
  onClose: () => void;
  onNavigate: (r: Route) => void;
  onOpenNote: (id: string) => void;
  onNewNote: () => void;
}) {
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const [active, setActive] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const q = query.trim();

  // Search as you type.
  useEffect(() => {
    if (!q) {
      setHits(null);
      return;
    }
    let live = true;
    const t = setTimeout(() => {
      store.search(q, 30).then((h) => live && setHits(h), () => live && setHits([]));
    }, 120);
    return () => {
      live = false;
      clearTimeout(t);
    };
  }, [q]);

  const notes = meetings.notes ?? [];
  const actions: Item[] = [
    { key: "new", icon: <PlusIcon />, label: "New note", hint: "⌘N", run: onNewNote },
    { key: "home", icon: <HomeIcon />, label: "Go to Home", run: () => onNavigate("home") },
    { key: "recipes", icon: <RecipeIcon />, label: "Go to Recipes", run: () => onNavigate("recipes") },
    { key: "settings", icon: <SettingsIcon />, label: "Go to Settings", run: () => onNavigate("settings") },
  ].filter((a) => a.label.toLowerCase().includes(q.toLowerCase()));
  const found: Item[] = q
    ? dedupe(hits ?? []).map((h) => {
        const n = notes.find((x) => x.id === h.meeting_id);
        return {
          key: `${h.meeting_id}-${h.field}`,
          icon: <NotesIcon />,
          label: n?.title || "Untitled",
          detail: h.field === "title" ? undefined : <><b>{FIELD[h.field]}</b> <Snippet text={h.snippet} /></>,
          hint: n && dayLabel(new Date(n.started_at)),
          run: () => onOpenNote(h.meeting_id),
        };
      })
    : notes.slice(0, 6).map((n) => ({
        key: n.id,
        icon: <NotesIcon />,
        label: n.title || "Untitled",
        hint: `${dayLabel(new Date(n.started_at))}, ${clockTime(n.started_at)}`,
        run: () => onOpenNote(n.id),
      }));
  // What was searched for comes first; without a search, what you can do.
  const groups = q
    ? [{ name: "Search results", items: found }, { name: "Actions", items: actions }]
    : [{ name: "Actions", items: actions }, { name: "Recent notes", items: found }];
  const all = groups.flatMap((g) => g.items);
  const current = Math.min(active, all.length - 1);

  useEffect(() => {
    list.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const pick = (i: Item) => {
    onClose();
    i.run();
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (all.length) setActive((current + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length);
    } else if (e.key === "Enter" && (e.target as HTMLElement).tagName === "INPUT" && all[current]) {
      e.preventDefault();
      pick(all[current]);
    }
  };

  return (
    <div className="cmdk-back" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="cmdk" role="dialog" aria-modal="true" aria-label="Search and commands" onKeyDown={onKeyDown}>
        <label className="cmdk__field">
          <SearchIcon />
          <input
            autoFocus
            type="search"
            aria-label="Search notes and transcripts"
            placeholder="Search notes and transcripts, or type a command"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActive(0);
            }}
          />
          <kbd>esc</kbd>
        </label>
        <div className="cmdk__list" ref={list}>
          {q && hits?.length === 0 && (
            <p className="cmdk__none">Nothing in your titles, notes or transcripts matches “{q}”.</p>
          )}
          {groups.map(
            (g) =>
              g.items.length > 0 && (
                <div key={g.name}>
                  <h3 className="cmdk__label">{g.name}</h3>
                  <ul aria-label={g.name}>
                    {g.items.map((i) => (
                      <li key={i.key}>
                        <button
                          className="cmdk__item"
                          data-active={i === all[current]}
                          onPointerMove={() => setActive(all.indexOf(i))}
                          onClick={() => pick(i)}
                        >
                          {i.icon}
                          <span className="cmdk__text">
                            {i.label}
                            {i.detail && <span className="cmdk__detail">{i.detail}</span>}
                          </span>
                          {i.hint && <span className="cmdk__hint">{i.hint}</span>}
                        </button>
                      </li>
                    ))}
                  </ul>
                </div>
              ),
          )}
        </div>
      </div>
    </div>
  );
}

const FIELD: Record<SearchHit["field"], string> = {
  title: "Title",
  notes: "My notes",
  enhanced: "AI notes",
  transcript: "Transcript",
};

/** One row per meeting and field. */
function dedupe(hits: SearchHit[]): SearchHit[] {
  const seen = new Set<string>();
  return hits.filter((h) => {
    const k = `${h.meeting_id}-${h.field}`;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

/** Renders the store's snippet, where the match is wrapped in [ ]. */
function Snippet({ text }: { text: string }) {
  return text
    .split(/(\[[^\]]*\])/g)
    .map((p, i) =>
      p.startsWith("[") && p.endsWith("]") ? <mark key={i}>{p.slice(1, -1)}</mark> : <span key={i}>{p}</span>,
    );
}

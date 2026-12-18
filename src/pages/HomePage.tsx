import { useCallback, useEffect, useRef, useState } from "react";
import { PlusIcon } from "../components/icons";
import { store, type MeetingSummary, type SearchHit } from "../lib/store";

export function HomePage({
  onNewNote,
  onOpenNote,
  searchRequest,
  serverConnected,
  onOpenSettings,
}: {
  onNewNote: () => void;
  onOpenNote: (id: string) => void;
  /** Changes when the app wants the search box focused. */
  searchRequest: number;
  serverConnected: boolean;
  onOpenSettings: () => void;
}) {
  const [notes, setNotes] = useState<MeetingSummary[] | null>(null);
  const [trash, setTrash] = useState<MeetingSummary[] | null>(null);
  const [showTrash, setShowTrash] = useState(false);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<SearchHit[] | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const refresh = useCallback(() => {
    store.listMeetings(200).then(setNotes, () => setNotes([]));
    store.listTrash().then(setTrash, () => setTrash([]));
  }, []);
  useEffect(refresh, [refresh]);

  useEffect(() => {
    if (searchRequest > 0) {
      searchRef.current?.focus();
      searchRef.current?.select();
    }
  }, [searchRequest]);

  // Search as you type.
  useEffect(() => {
    const q = query.trim();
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
  }, [query]);

  const titleOf = (id: string) => notes?.find((n) => n.id === id)?.title ?? "Untitled";

  return (
    <div className="page">
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <h1 className="display">Home</h1>
        <button className="btn btn--primary" onClick={onNewNote}>
          <PlusIcon /> New note
        </button>
      </div>

      <div className="search">
        <input
          ref={searchRef}
          type="search"
          className="search__input"
          placeholder="Search notes and transcripts"
          aria-label="Search notes and transcripts"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && setQuery("")}
        />
      </div>

      {!serverConnected && (
        <div className="notice">
          <span>Connect your Porridge server to transcribe meetings and write notes.</span>
          <button className="btn btn--soft" onClick={onOpenSettings}>
            Open Settings
          </button>
        </div>
      )}

      {hits ? (
        <>
          <h2 className="section-label">Results</h2>
          {hits.length === 0 ? (
            <div className="empty">
              <strong>No matches</strong>
              Nothing in your titles, notes or transcripts matches “{query.trim()}”.
            </div>
          ) : (
            <ul className="notelist" aria-label="Search results">
              {dedupe(hits).map((h) => (
                <li key={`${h.meeting_id}-${h.field}`}>
                  <button className="noterow" onClick={() => onOpenNote(h.meeting_id)}>
                    <span className="noterow__title">{titleOf(h.meeting_id)}</span>
                    <span className="noterow__snippet">
                      <span className="noterow__field">{FIELD[h.field]}</span>
                      <Snippet text={h.snippet} />
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </>
      ) : (
        <>
          <h2 className="section-label">Coming up</h2>
          <div className="empty">
            <strong>No upcoming meetings</strong>
            Connect your calendar to see meetings here and start notes in one click.
          </div>

          {notes === null ? null : notes.length === 0 ? (
            <>
              <h2 className="section-label">Notes</h2>
              <div className="empty">
                <strong>No notes yet</strong>
                Start a note when your next call begins. Porridge transcribes it and writes up your notes.
              </div>
            </>
          ) : (
            byDay(notes).map(([day, items]) => (
              <section key={day} aria-label={day}>
                <h2 className="section-label">{day}</h2>
                <ul className="notelist">
                  {items.map((n) => (
                    <li key={n.id} className="notelist__item">
                      <button className="noterow" onClick={() => onOpenNote(n.id)}>
                        <span className="noterow__title">{n.title || "Untitled"}</span>
                        <span className="noterow__time">{time(n.started_at)}</span>
                      </button>
                      <button
                        className="noterow__action"
                        aria-label={`Move ${n.title || "Untitled"} to trash`}
                        title="Move to trash"
                        onClick={() => store.trashMeeting(n.id).then(refresh)}
                      >
                        ✕
                      </button>
                    </li>
                  ))}
                </ul>
              </section>
            ))
          )}

          {trash && trash.length > 0 && (
            <div className="trash">
              <button className="linkbtn" onClick={() => setShowTrash((v) => !v)} aria-expanded={showTrash}>
                Trash ({trash.length})
              </button>
              {showTrash && (
                <ul className="notelist" aria-label="Trash">
                  {trash.map((n) => (
                    <li key={n.id} className="notelist__item">
                      <span className="noterow noterow--muted">
                        <span className="noterow__title">{n.title || "Untitled"}</span>
                        <span className="noterow__time">{dayLabel(new Date(n.started_at))}</span>
                      </span>
                      <button className="btn btn--soft" onClick={() => store.restoreMeeting(n.id).then(refresh)}>
                        Restore
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
}

const FIELD: Record<SearchHit["field"], string> = {
  title: "Title",
  notes: "Notes",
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
  const parts = text.split(/(\[[^\]]*\])/g);
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith("[") && p.endsWith("]") ? <mark key={i}>{p.slice(1, -1)}</mark> : <span key={i}>{p}</span>,
      )}
    </>
  );
}

function dayLabel(d: Date): string {
  const today = new Date();
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((start(today) - start(d)) / 86_400_000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  return d.toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    ...(d.getFullYear() !== today.getFullYear() ? { year: "numeric" } : {}),
  });
}

function time(iso: string): string {
  return new Date(iso).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** Groups newest-first notes by day label, keeping order. */
function byDay(notes: MeetingSummary[]): [string, MeetingSummary[]][] {
  const groups: [string, MeetingSummary[]][] = [];
  for (const n of notes) {
    const label = dayLabel(new Date(n.started_at));
    const last = groups[groups.length - 1];
    if (last && last[0] === label) last[1].push(n);
    else groups.push([label, [n]]);
  }
  return groups;
}

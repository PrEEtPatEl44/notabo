import { useState, type KeyboardEvent } from "react";
import { ComingUp } from "../components/ComingUp";
import { PlusIcon, SearchIcon, ServerIcon, TrashIcon } from "../components/icons";
import { VoiceTile } from "../components/VoiceTile";
import { byDay, clockTime, dayLabel, duration, someNames, type Meetings } from "../lib/meetings";
import { store } from "../lib/store";

export function HomePage({
  meetings,
  onNewNote,
  onSearch,
  onOpenNote,
  serverConnected,
  onOpenSettings,
}: {
  meetings: Meetings;
  onNewNote: () => void;
  onSearch: () => void;
  /** `start` begins transcribing it. */
  onOpenNote: (id: string, start?: boolean) => void;
  serverConnected: boolean;
  onOpenSettings: () => void;
}) {
  const { notes, trash, voices, recordingId } = meetings;
  const [wantTrash, setWantTrash] = useState(false);
  const recordingNote = notes?.find((n) => n.id === recordingId);
  const past = byDay((notes ?? []).filter((n) => n.id !== recordingId));
  const showTrash = wantTrash && trash.length > 0;

  return (
    <>
      <header className="hometop" data-tauri-drag-region="deep">
        <h1>Meetings</h1>
        <button className="btn btn--lg" onClick={onSearch}>
          <SearchIcon />
          Search
        </button>
        <button className="btn btn--lg" onClick={onNewNote}>
          <PlusIcon />
          New note
        </button>
      </header>
      <div className="scroll">
        <div className="home" onKeyDown={moveBetweenRows}>
          {!serverConnected && (
            <div className="notice">
              <ServerIcon />
              <span>Connect your Notabo server to transcribe meetings and write notes.</span>
              <button className="btn" onClick={onOpenSettings}>
                Open Settings
              </button>
            </div>
          )}
          {recordingNote && (
            <article className="recnow" aria-label="Recording now">
              <span className="rec-dot" />
              <span className="recnow__when">Recording now</span>
              <h2>{recordingNote.title || "Untitled"}</h2>
              <button className="btn" onClick={() => onOpenNote(recordingNote.id)}>
                Open note
              </button>
            </article>
          )}
          <ComingUp onOpenNote={onOpenNote} onOpenSettings={onOpenSettings} />
          {notes?.length === 0 && trash.length === 0 && (
            <div className="empty">
              <strong>No notes yet</strong>
              Start a note when your next call begins. Notabo transcribes it and writes up your notes.
              <button className="btn btn--primary" onClick={onNewNote}>
                Start a note
              </button>
            </div>
          )}
          {(past.length > 0 || trash.length > 0) && (
            <div className="hometabs">
              <button aria-pressed={!showTrash} onClick={() => setWantTrash(false)}>
                Past notes
              </button>
              {trash.length > 0 && (
                <button aria-label={`Trash (${trash.length})`} aria-pressed={showTrash} onClick={() => setWantTrash(true)}>
                  Trash <span>{trash.length}</span>
                </button>
              )}
            </div>
          )}
          {showTrash ? (
            <ul className="rows" aria-label="Trash">
              {trash.map((n) => (
                <li key={n.id} className="rowitem">
                  <span className="pastnote">
                    <VoiceTile />
                    <span className="pastnote__text">
                      <span className="pastnote__title">{n.title || "Untitled"}</span>
                      <span className="pastnote__meta">{dayLabel(new Date(n.started_at))}</span>
                    </span>
                  </span>
                  <button className="btn" onClick={() => store.restoreMeeting(n.id)}>
                    Restore
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            past.map(([label, items]) => {
              // The card above has what's left of today.
              const day = label === "Today" ? "Earlier today" : label;
              return (
                <section key={day} aria-label={day}>
                  <h2 className="day__label">{day}</h2>
                  <ul className="rows">
                    {items.map((n) => (
                      <li key={n.id} className="rowitem">
                        <button className="pastnote" data-row onClick={() => onOpenNote(n.id)}>
                          <VoiceTile voices={voices[n.id]} />
                          <span className="pastnote__text">
                            <span className="pastnote__title">{n.title || "Untitled"}</span>
                            <span className="pastnote__meta">
                              {[clockTime(n.started_at), n.ended_at && duration(n.started_at, n.ended_at)].filter(Boolean).join(", ")}
                            </span>
                          </span>
                          <span className="pastnote__who">{someNames(voices[n.id]?.people ?? [])}</span>
                        </button>
                        <button
                          className="iconbtn row__action"
                          aria-label={`Move ${n.title || "Untitled"} to trash`}
                          title="Move to trash"
                          onClick={() => store.trashMeeting(n.id)}
                        >
                          <TrashIcon />
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              );
            })
          )}
        </div>
      </div>
    </>
  );
}

/** Up and down move between the rows, and Enter opens one. */
function moveBetweenRows(e: KeyboardEvent<HTMLElement>) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("button[data-row]")];
  const at = rows.findIndex((r) => r.parentElement!.contains(document.activeElement));
  const next = rows[at + (e.key === "ArrowDown" ? 1 : -1)];
  if (at < 0 || !next) return;
  e.preventDefault();
  next.focus();
}

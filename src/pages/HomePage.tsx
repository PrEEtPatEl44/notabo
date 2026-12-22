import { useState, type KeyboardEvent } from "react";
import { ComingUp } from "../components/ComingUp";
import { ServerIcon, TrashIcon } from "../components/icons";
import { Panel } from "../components/Panel";
import { StatusIcon } from "../components/StatusIcon";
import { byDay, clockTime, dayLabel, type Meetings } from "../lib/meetings";
import { store } from "../lib/store";

export function HomePage({
  meetings,
  onNewNote,
  onOpenNote,
  serverConnected,
  onOpenSettings,
}: {
  meetings: Meetings;
  onNewNote: () => void;
  /** `start` begins transcribing it. */
  onOpenNote: (id: string, start?: boolean) => void;
  serverConnected: boolean;
  onOpenSettings: () => void;
}) {
  const { notes, trash, recordingId } = meetings;
  const [wantTrash, setWantTrash] = useState(false);
  const showTrash = wantTrash && trash.length > 0;

  return (
    <Panel
      title={<h1 className="head__title">Home</h1>}
      tabs={
        trash.length > 0 && (
          <>
            <button className="tab" aria-pressed={!showTrash} onClick={() => setWantTrash(false)}>
              Meetings
            </button>
            <button className="tab" aria-label={`Trash (${trash.length})`} aria-pressed={showTrash} onClick={() => setWantTrash(true)}>
              Trash <span className="tab__count">{trash.length}</span>
            </button>
          </>
        )
      }
    >
      {showTrash ? (
        <ul className="rows" aria-label="Trash">
          {trash.map((n) => (
            <li key={n.id} className="rowitem">
              <span className="row row--still">
                <TrashIcon />
                <span className="row__title">{n.title || "Untitled"}</span>
                <span className="row__time">{dayLabel(new Date(n.started_at))}</span>
              </span>
              <button className="btn" onClick={() => store.restoreMeeting(n.id)}>
                Restore
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <div onKeyDown={moveBetweenRows}>
          {!serverConnected && (
            <div className="notice">
              <ServerIcon />
              <span>Connect your Notabo server to transcribe meetings and write notes.</span>
              <button className="btn" onClick={onOpenSettings}>
                Open Settings
              </button>
            </div>
          )}
          <ComingUp onOpenNote={onOpenNote} onOpenSettings={onOpenSettings} />
          {notes?.length === 0 && (
            <div className="empty">
              <strong>No notes yet</strong>
              Start a note when your next call begins. Notabo transcribes it and writes up your notes.
              <button className="btn btn--primary" onClick={onNewNote}>
                Start a note
              </button>
            </div>
          )}
          {byDay(notes ?? []).map(([label, items]) => {
            // Coming up has a group for what's left of today.
            const day = label === "Today" ? "Earlier today" : label;
            return (
            <section key={day} aria-label={day}>
              <h2 className="group">
                {day}
                <span className="group__count">{items.length}</span>
              </h2>
              <ul className="rows">
                {items.map((n) => (
                  <li key={n.id} className="rowitem">
                    <button className="row" onClick={() => onOpenNote(n.id)}>
                      <StatusIcon status={n.id === recordingId ? "recording" : n.ended_at ? "done" : "empty"} />
                      <span className="row__title">{n.title || "Untitled"}</span>
                      {n.id === recordingId && <span className="tag tag--rec">Recording</span>}
                      <span className="row__time">{clockTime(n.started_at)}</span>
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
          })}
        </div>
      )}
    </Panel>
  );
}

/** Up and down move between the rows, and Enter opens one. */
function moveBetweenRows(e: KeyboardEvent<HTMLElement>) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("button.row")];
  const at = rows.findIndex((r) => r.parentElement!.contains(document.activeElement));
  const next = rows[at + (e.key === "ArrowDown" ? 1 : -1)];
  if (at < 0 || !next) return;
  e.preventDefault();
  next.focus();
}

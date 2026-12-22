import { useState, type KeyboardEvent } from "react";
import { ConfirmTrash } from "../components/ConfirmTrash";
import { ComingUp } from "../components/ComingUp";
import { CloseIcon, ExpandIcon, PlusIcon, SearchIcon, ServerIcon, TrashIcon } from "../components/icons";
import { AskAll, Conversation } from "../components/LibraryChat";
import { VoiceTile } from "../components/VoiceTile";
import type { Place } from "../lib/chat";
import type { LibraryChat } from "../lib/libraryChat";
import { byDay, clockTime, duration, someNames, type Meetings } from "../lib/meetings";
import { store, type MeetingSummary } from "../lib/store";

export function HomePage({
  meetings,
  onNewNote,
  onSearch,
  onOpenNote,
  serverConnected,
  onOpenSettings,
  chat,
  onOpenPlace,
  onOpenChat,
}: {
  meetings: Meetings;
  onNewNote: () => void;
  onSearch: () => void;
  /** `start` begins transcribing it. */
  onOpenNote: (id: string, start?: boolean) => void;
  serverConnected: boolean;
  onOpenSettings: () => void;
  chat: LibraryChat;
  onOpenPlace: (p: Place) => void;
  /** The chat with the page to itself. */
  onOpenChat: () => void;
}) {
  const { notes, voices, recordingId } = meetings;
  const [chatOpen, setChatOpen] = useState(chat.turns.length > 0);
  const [toTrash, setToTrash] = useState<MeetingSummary | null>(null);
  const recordingNote = notes?.find((n) => n.id === recordingId);
  const past = byDay((notes ?? []).filter((n) => n.id !== recordingId));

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
          {notes?.length === 0 && (
            <div className="empty">
              <strong>No notes yet</strong>
              Start a note when your next call begins. Notabo transcribes it and writes up your notes.
              <button className="btn btn--primary" onClick={onNewNote}>
                Start a note
              </button>
            </div>
          )}
          {past.length > 0 && <h2 className="past">Past notes</h2>}
          {past.map(([label, items]) => {
            // The card above has what's left of today.
            const day = label === "Today" ? "Earlier today" : label;
            return (
              <section key={day} aria-label={day}>
                <h3 className="day__label">{day}</h3>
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
                        onClick={() => setToTrash(n)}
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
      </div>
      {notes !== null && notes.length > 0 && (
        <div className="dock">
          <div
            className="dock__in"
            onKeyDown={(e) => {
              if (e.key !== "Escape") return;
              setChatOpen(false);
              (document.activeElement as HTMLElement | null)?.blur();
            }}
          >
            {chatOpen && chat.turns.length > 0 && (
              <div className="chat">
                <div className="chat__head">
                  <button className="linkbtn" onClick={chat.clear}>
                    New chat
                  </button>
                  <span className="spacer" />
                  <button className="iconbtn" aria-label="Open full chat" title="Open full chat" onClick={onOpenChat}>
                    <ExpandIcon />
                  </button>
                  <button className="iconbtn" aria-label="Close chat" title="Close" onClick={() => setChatOpen(false)}>
                    <CloseIcon />
                  </button>
                </div>
                <Conversation chat={chat} onOpenPlace={onOpenPlace} />
              </div>
            )}
            {!chatOpen && chat.turns.length > 0 && (
              <button className="btn dock__back" onMouseDown={(e) => e.preventDefault()} onClick={() => setChatOpen(true)}>
                Show chat
              </button>
            )}
            <AskAll chat={chat} onAsk={() => setChatOpen(true)} />
          </div>
        </div>
      )}
      {toTrash && (
        <ConfirmTrash
          title={toTrash.title}
          onCancel={() => setToTrash(null)}
          onConfirm={() => {
            setToTrash(null);
            void store.trashMeeting(toTrash.id);
          }}
        />
      )}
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

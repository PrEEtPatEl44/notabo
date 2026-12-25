import { useState, type KeyboardEvent } from "react";
import { ConfirmTrash } from "../components/ConfirmTrash";
import { ComingUp, RefreshCalendar, useComingUp } from "../components/ComingUp";
import { ChatBox } from "../components/ChatBox";
import { ExpandIcon, PlusIcon, ServerIcon, TrashIcon } from "../components/icons";
import { PlatformIcon } from "../components/PlatformIcon";
import { AskAll, Conversation } from "../components/LibraryChat";
import type { Place } from "../lib/chat";
import type { LibraryChat } from "../lib/libraryChat";
import { byDay, clockTime, type Meetings } from "../lib/meetings";
import { store, type MeetingSummary } from "../lib/store";

export function HomePage({
  meetings,
  onNewNote,
  onOpenNote,
  serverConnected,
  onOpenSettings,
  chat,
  onOpenPlace,
  onOpenChat,
}: {
  meetings: Meetings;
  onNewNote: () => void;
  /** `start` begins transcribing it. */
  onOpenNote: (id: string, start?: boolean) => void;
  serverConnected: boolean;
  onOpenSettings: () => void;
  chat: LibraryChat;
  onOpenPlace: (p: Place) => void;
  /** The chat with the page to itself. */
  onOpenChat: () => void;
}) {
  const { notes, people, recordingId } = meetings;
  const coming = useComingUp();
  const [chatOpen, setChatOpen] = useState(chat.turns.length > 0);
  const [toTrash, setToTrash] = useState<MeetingSummary | null>(null);
  const recordingNote = notes?.find((n) => n.id === recordingId);
  const past = byDay((notes ?? []).filter((n) => n.id !== recordingId));

  return (
    <>
      <header className="hometop" data-tauri-drag-region="deep">
        <h1>Coming up</h1>
        <RefreshCalendar coming={coming} />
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
          <ComingUp coming={coming} onOpenNote={onOpenNote} onOpenSettings={onOpenSettings} />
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
              <section key={day} className="day" aria-label={day}>
                <h3 className="day__label">{day}</h3>
                <ul className="rows">
                  {items.map((n) => (
                    <li key={n.id} className="rowitem">
                      <button className="row pastnote" data-row onClick={() => onOpenNote(n.id)}>
                        <span className="row__text">
                          <span className="row__title">{n.title || "Untitled"}</span>
                          {people[n.id]?.length > 0 && <span className="row__sub">{people[n.id].join(", ")}</span>}
                        </span>
                        <PlatformIcon platform={n.platform} />
                        <span className="row__end">{clockTime(n.started_at)}</span>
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
          <div className="dock__in">
            <ChatBox
              open={chatOpen && chat.turns.length > 0}
              label="Chat about all meetings"
              sent={chat.turns.filter((t) => t.role === "user").length}
              watch={`${chat.turns.length} ${chat.answer?.length} ${chat.error}`}
              onClose={() => setChatOpen(false)}
              actions={
                <>
                  <button className="btn btn--quiet" onClick={chat.clear}>
                    New chat
                  </button>
                  <button className="iconbtn" aria-label="Open full chat" title="Open full chat" onClick={onOpenChat}>
                    <ExpandIcon />
                  </button>
                </>
              }
              log={<Conversation chat={chat} onOpenPlace={onOpenPlace} />}
            >
              <AskAll chat={chat} onOpen={() => setChatOpen(true)} />
            </ChatBox>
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

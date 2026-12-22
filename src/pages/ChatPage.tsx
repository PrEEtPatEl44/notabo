import { AskAll, Conversation } from "../components/LibraryChat";
import { Panel } from "../components/Panel";
import type { Place } from "../lib/chat";
import type { LibraryChat } from "../lib/libraryChat";

/** The chat about all meetings, with the whole page to itself. */
export function ChatPage({ chat, onOpenPlace }: { chat: LibraryChat; onOpenPlace: (p: Place) => void }) {
  const started = chat.turns.length > 0;
  return (
    <Panel
      title={<h1 className="head__title">Chat</h1>}
      actions={
        started && (
          <button className="btn" onClick={chat.clear}>
            New chat
          </button>
        )
      }
      footer={
        <div className="chatfoot">
          <AskAll key={started ? "going" : "new"} chat={chat} autoFocus />
        </div>
      }
    >
      <div className="chatpage">
        {started ? (
          <Conversation chat={chat} onOpenPlace={onOpenPlace} />
        ) : (
          <div className="empty">
            <strong>Ask about any of your meetings</strong>
            Answers link to the note they came from.
          </div>
        )}
      </div>
    </Panel>
  );
}

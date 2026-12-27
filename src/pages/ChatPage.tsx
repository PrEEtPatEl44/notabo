import { useEffect, useRef, useState } from "react";
import { Confirm } from "../components/ConfirmTrash";
import { ChevronIcon, PlusIcon, RecipeIcon, TrashIcon } from "../components/icons";
import { AskAll, Conversation } from "../components/LibraryChat";
import { Panel } from "../components/Panel";
import type { Place, SavedChat } from "../lib/chat";
import type { LibraryChat } from "../lib/libraryChat";
import { clockTime, dayLabel } from "../lib/meetings";
import { recipes as recipesApi, type Recipe } from "../lib/recipes";
import { useMenu } from "../lib/useMenu";

/** Listed before "Show all". */
const RECENT = 6;

/** The chat about all meetings, with the whole page to itself. */
export function ChatPage({ chat, onOpenPlace, onOpenRecipes }: { chat: LibraryChat; onOpenPlace: (p: Place) => void; onOpenRecipes: () => void }) {
  const started = chat.id !== null || chat.turns.length > 0;
  const endRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [chat.turns, chat.answer, chat.error]);
  return (
    <Panel
      title={<h1 className="head__title">Chat</h1>}
      actions={
        started && (
          <>
            {chat.saved.length > 0 && <RecentMenu chat={chat} />}
            <button className="btn" onClick={chat.clear}>
              <PlusIcon />
              New chat
            </button>
          </>
        )
      }
      footer={
        <div className="chatfoot">
          <AskAll key={started ? "going" : "new"} chat={chat} autoFocus noRecipes />
        </div>
      }
    >
      <div className="chatpage">
        {started ? (
          <div className="talk" role="log" aria-label="Chat about all meetings">
            <Conversation chat={chat} onOpenPlace={onOpenPlace} />
            <div ref={endRef} />
          </div>
        ) : (
          <Start chat={chat} onOpenRecipes={onOpenRecipes} />
        )}
      </div>
    </Panel>
  );
}

/** Before the first question: earlier chats to go back to, and recipes to run. */
function Start({ chat, onOpenRecipes }: { chat: LibraryChat; onOpenRecipes: () => void }) {
  const [recipes, setRecipes] = useState<Recipe[]>([]);
  const [all, setAll] = useState(false);
  const [toDelete, setToDelete] = useState<SavedChat | null>(null);
  useEffect(() => {
    recipesApi.list().then((r) => setRecipes(r.filter((x) => x.scope === "multi_meeting")), () => {});
  }, []);
  return (
    <>
      <div className="chatstart">
        <h2>Ask about any of your meetings</h2>
        <p>Answers link to the note they came from.</p>
      </div>
      {chat.error && (
        <p className="alert" role="alert">
          {chat.error}
        </p>
      )}
      {chat.saved.length > 0 && (
        <section aria-label="Recent chats">
          <h3 className="chatpage__label">Recent chats</h3>
          <ul className="rows">
            {chat.saved.slice(0, all ? undefined : RECENT).map((c) => (
              <li key={c.id} className="rowitem">
                <button className="row" onClick={() => chat.open(c.id)}>
                  <span className="row__title">{c.title}</span>
                  <span className="row__end">{when(c.updated_at)}</span>
                </button>
                <button className="iconbtn row__action" aria-label={`Delete ${c.title}`} title="Delete" onClick={() => setToDelete(c)}>
                  <TrashIcon />
                </button>
              </li>
            ))}
          </ul>
          {!all && chat.saved.length > RECENT && (
            <button className="linkbtn" onClick={() => setAll(true)}>
              Show all {chat.saved.length}
            </button>
          )}
        </section>
      )}
      {recipes.length > 0 && (
        <section aria-label="Recipes">
          <h3 className="chatpage__label">Recipes</h3>
          <div className="chips">
            {recipes.map((r) => (
              <button key={r.id} className="btn" title={`/${r.slash_command}`} onClick={() => chat.ask("", r.slash_command)}>
                <RecipeIcon />
                {r.name}
              </button>
            ))}
            <button className="btn btn--quiet" onClick={onOpenRecipes}>
              All recipes
            </button>
          </div>
        </section>
      )}
      {toDelete && (
        <Confirm
          title={`Delete “${toDelete.title}”?`}
          action="Delete chat"
          onCancel={() => setToDelete(null)}
          onConfirm={() => {
            chat.remove(toDelete.id);
            setToDelete(null);
          }}
        >
          You can't get it back. Your notes stay.
        </Confirm>
      )}
    </>
  );
}

function RecentMenu({ chat }: { chat: LibraryChat }) {
  const { open, setOpen, ref } = useMenu();
  return (
    <div className="more" ref={ref}>
      <button className="btn btn--quiet" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        Recent chats
        <ChevronIcon />
      </button>
      {open && (
        <div className="menu menu--right menu--chats" role="menu" aria-label="Recent chats">
          {chat.saved.map((c) => (
            <button
              key={c.id}
              role="menuitemradio"
              aria-checked={c.id === chat.id}
              onClick={() => {
                setOpen(false);
                if (c.id !== chat.id) chat.open(c.id);
              }}
            >
              <span className="row__title">{c.title}</span>
              <span className="row__end">{when(c.updated_at)}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** The time for today, the day before that. */
function when(iso: string): string {
  const day = dayLabel(new Date(iso));
  return day === "Today" ? clockTime(iso) : day;
}

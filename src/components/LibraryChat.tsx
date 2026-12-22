import { useEffect, useRef, useState } from "react";
import { calendar } from "../lib/calendar";
import { pieces, plain, type Place } from "../lib/chat";
import type { LibraryChat } from "../lib/libraryChat";
import { someNames } from "../lib/meetings";
import { recipes as recipesApi, type Recipe } from "../lib/recipes";
import { RecipeIcon, SendIcon } from "./icons";

/** What was asked and answered, about all meetings. */
export function Conversation({ chat, onOpenPlace }: { chat: LibraryChat; onOpenPlace: (p: Place) => void }) {
  const { turns, answer, places, error } = chat;
  const endRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [turns, answer, error]);
  return (
    <div className="talk" role="log" aria-label="Chat about all meetings">
      {turns.map((t, i) =>
        t.role === "user" ? (
          <div key={i} className="chat__q">
            {t.label ?? t.content}
          </div>
        ) : (
          <div key={i} className="chat__a">
            <Text content={t.content} lookup={(n) => t.cites[n]} onOpenPlace={onOpenPlace} />
            <div className="chat__actions">
              <Copy text={plain(t.content)} />
              <span className="muted">From {someNames(t.meetings.map((m) => m.title))}</span>
            </div>
          </div>
        ),
      )}
      {answer !== null && (
        <div className="chat__a" aria-busy>
          {answer ? <Text content={answer} lookup={(n) => places[n - 1]} onOpenPlace={onOpenPlace} /> : "Looking through your meetings…"}
        </div>
      )}
      {error && (
        <p className="chat__error" role="alert">
          {error}
        </p>
      )}
      <div ref={endRef} />
    </div>
  );
}

function Text({ content, lookup, onOpenPlace }: { content: string; lookup: (n: number) => Place | undefined; onOpenPlace: (p: Place) => void }) {
  return pieces(content).map((p, i) => {
    if ("text" in p) return <span key={i}>{p.text}</span>;
    // One link per meeting, to the first moment cited in it.
    const hits = p.cite.map(lookup).filter((h): h is Place => !!h);
    const first = hits.filter((h, at) => hits.findIndex((x) => x.meeting_id === h.meeting_id) === at);
    return first.map((h) => (
      <button key={`${i}${h.meeting_id}`} className="cite cite--note" title={`Open ${h.title}`} onClick={() => onOpenPlace(h)}>
        {h.title}
      </button>
    ));
  });
}

function Copy({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      className="linkbtn"
      onClick={() =>
        navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        })
      }
    >
      {copied ? "Copied" : "Copy"}
    </button>
  );
}

/** The box to ask in, with a few questions to start from and the recipes. */
export function AskAll({ chat, onAsk, autoFocus }: { chat: LibraryChat; onAsk?: () => void; autoFocus?: boolean }) {
  const [question, setQuestion] = useState("");
  const [recipes, setRecipes] = useState<Recipe[]>([]);
  const [active, setActive] = useState(0);
  const [focused, setFocused] = useState(false);
  const [next, setNext] = useState<{ title: string; people: string } | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const busy = chat.answer !== null;

  useEffect(() => {
    recipesApi.list().then((all) => setRecipes(all.filter((r) => r.scope === "multi_meeting")), () => {});
    calendar.view().then(
      (v) => {
        const e = v.upcoming.find((x) => x.attendees.length > 0);
        setNext(e ? { title: e.title, people: e.attendees.map((a) => a.name ?? a.email.split("@")[0]).join(", ") } : null);
      },
      () => {},
    );
  }, []);

  const ask = (q: string, recipe: string | null = null) => {
    if (busy) return;
    setQuestion("");
    chat.ask(q, recipe);
    onAsk?.();
  };
  // "/" lists the recipes; text after "/command " is extra instructions.
  const slash = /^\/([\w-]*)$/.exec(question)?.[1].toLowerCase();
  const matches = slash === undefined ? [] : recipes.filter((r) => r.slash_command.startsWith(slash) || r.name.toLowerCase().includes(slash));
  const submit = () => {
    const typed = /^\/([\w-]+)\s+(.*)$/.exec(question);
    if (typed && recipes.some((r) => r.slash_command === typed[1].toLowerCase())) return ask(typed[2], typed[1].toLowerCase());
    if (matches.length) return ask("", matches[Math.min(active, matches.length - 1)].slash_command);
    if (question.trim()) ask(question);
  };
  const starters: [string, string][] = [
    ["What do I owe people?", "What do I owe people?"],
    ["What changed this week?", "What changed this week?"],
    ...(next ? [[`Prepare me for ${next.title}`, `Prepare me for ${next.title} with ${next.people}`] as [string, string]] : []),
  ];

  return (
    <>
      {matches.length > 0 && (
        <ul className="slashmenu slashmenu--all" role="listbox" aria-label="Recipes">
          {matches.map((r, i) => (
            <li
              key={r.id}
              role="option"
              aria-selected={i === active}
              onMouseDown={(e) => {
                e.preventDefault();
                ask("", r.slash_command);
              }}
            >
              <strong>/{r.slash_command}</strong> <span className="muted">{r.name}</span>
            </li>
          ))}
        </ul>
      )}
      {/* Clicking one must not take focus from the box: Home hides these without it. */}
      <div className="starters" onMouseDown={(e) => e.preventDefault()}>
        {chat.turns.length === 0 &&
          starters.map(([name, q]) => (
            <button key={name} className="starter" title={name} onClick={() => ask(q)}>
              <span>{name}</span>
            </button>
          ))}
        <span className="spacer" />
        {chat.turns.length === 0 && recipes.length > 0 && (
          <button
            className="starter"
            onClick={() => {
              setQuestion(question === "/" ? "" : "/");
              setActive(0);
              inputRef.current?.focus();
            }}
          >
            <RecipeIcon />
            Recipes
          </button>
        )}
      </div>
      <form
        className="askall"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          ref={inputRef}
          autoFocus={autoFocus}
          aria-label="Ask about your meetings"
          placeholder={chat.turns.length ? "Ask a follow-up" : focused ? "Ask about your meetings, or / for recipes" : "Ask about your meetings"}
          onFocus={() => setFocused(true)}
          onBlur={() => setFocused(false)}
          value={question}
          onChange={(e) => {
            setQuestion(e.target.value);
            setActive(0);
          }}
          onKeyDown={(e) => {
            if (!matches.length) return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setActive((a) => (a + (e.key === "ArrowDown" ? 1 : matches.length - 1)) % matches.length);
            } else if (e.key === "Tab") {
              e.preventDefault();
              setQuestion(`/${matches[Math.min(active, matches.length - 1)].slash_command} `);
            } else if (e.key === "Escape") {
              e.stopPropagation();
              setQuestion("");
            }
          }}
        />
        <button className="askbar__send" aria-label="Send" title="Send" disabled={busy || !question.trim()}>
          <SendIcon />
        </button>
      </form>
    </>
  );
}

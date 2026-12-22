import { useEffect, useRef, useState } from "react";
import { chat as chatApi, onChat, pieces, plain, type ChatMessage, type Spans } from "../lib/chat";
import { CloseIcon, ExpandIcon, SendIcon } from "./icons";
import { stamp } from "./Transcript";
import { recipes as recipesApi, type Recipe } from "../lib/recipes";

type Span = { start_ms: number; end_ms: number };

const LIVE_SUGGESTIONS = ["What did I miss?", "What are the action items so far?"];
const AFTER_SUGGESTIONS = ["Summarize this meeting", "List the action items", "Draft a follow-up email"];

/** The "Ask anything" bar and, once used, the conversation above it. */
export function MeetingChat({
  meetingId,
  live,
  hasContent,
  onCite,
  onAddToNotes,
}: {
  meetingId: string;
  live: boolean;
  /** There's a transcript or notes to ask about. */
  hasContent: boolean;
  onCite: (span: Span) => void;
  /** Adds an answer to the note; `undefined` while that isn't possible. */
  onAddToNotes?: (answer: ChatMessage) => void;
}) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [recipeList, setRecipeList] = useState<Recipe[]>([]);
  const [active, setActive] = useState(0);
  // Numbering for the answer that's streaming now (saved answers carry their own).
  const [spans, setSpans] = useState<Spans>([]);
  const [open, setOpen] = useState(false);
  const [tall, setTall] = useState(false);
  const [focused, setFocused] = useState(false);
  const [question, setQuestion] = useState("");
  const [answer, setAnswer] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const endRef = useRef<HTMLDivElement>(null);
  // The bar was focused before the history loaded: open it once it arrives.
  const wantOpen = useRef(false);

  useEffect(() => {
    let alive = true;
    chatApi.get(meetingId).then(
      (m) => {
        if (!alive) return;
        setMessages(m);
        if (wantOpen.current && m.length) setOpen(true);
      },
      () => {},
    );
    const un = onChat((e) => {
      if (e.meeting_id !== meetingId) return;
      if (e.type === "started") {
        setSpans(e.spans);
        setAnswer("");
      } else if (e.type === "delta") setAnswer((a) => (a ?? "") + e.text);
      else if (e.type === "done") {
        setMessages((m) => [...m, e.message]);
        setAnswer(null);
      } else {
        setError(e.message);
        setAnswer(null);
      }
    });
    return () => {
      alive = false;
      un.then((f) => f());
    };
  }, [meetingId]);

  useEffect(() => {
    recipesApi.list().then((r) => setRecipeList(r.filter((x) => x.scope === "single_meeting")), () => {});
  }, []);

  useEffect(() => {
    endRef.current?.scrollIntoView({ block: "end" });
  }, [messages, answer, open]);

  const busy = answer !== null;
  const ask = (q: string, recipe: string | null = null) => {
    q = q.trim();
    if ((!q && !recipe) || busy) return;
    setOpen(true);
    setError(null);
    setQuestion("");
    setAnswer("");
    const label = recipe ? `/${recipe}${q ? ` ${q}` : ""}` : null;
    setMessages((m) => [...m, { role: "user", content: q, label, cites: {}, created_at: new Date().toISOString() }]);
    chatApi.ask(meetingId, q, recipe).catch((e) => {
      setError(String(e));
      setAnswer(null);
    });
  };

  const cite = (hits: [number, number][]) => {
    if (!hits.length) return;
    setOpen(false);
    onCite({ start_ms: Math.min(...hits.map((s) => s[0])), end_ms: Math.max(...hits.map((s) => s[1])) });
  };

  // "/" at the start of the bar lists recipes; text after "/cmd " is extra instructions.
  const slash = /^\/([\w-]*)$/.exec(question);
  const matches = slash ? recipeList.filter((r) => r.slash_command.startsWith(slash[1].toLowerCase()) || r.name.toLowerCase().includes(slash[1].toLowerCase())) : [];
  const typedRecipe = /^\/([\w-]+)\s+(.*)$/.exec(question);
  const runRecipe = (r: Recipe, extra = "") => ask(extra, r.slash_command);
  const submit = () => {
    if (typedRecipe) {
      const r = recipeList.find((x) => x.slash_command === typedRecipe[1].toLowerCase());
      if (r) return runRecipe(r, typedRecipe[2]);
    }
    if (slash && matches.length) return runRecipe(matches[Math.min(active, matches.length - 1)]);
    ask(question);
  };

  const suggestions = live ? LIVE_SUGGESTIONS : AFTER_SUGGESTIONS;
  return (
    <>
      {open && (
        <div className={tall ? "chat chat--tall" : "chat"} role="log" aria-label="Chat">
          <div className="chat__head">
            <h2>Chat</h2>
            <span className="spacer" />
            <button className="iconbtn" onClick={() => setTall(!tall)} aria-label={tall ? "Make chat smaller" : "Make chat bigger"} title={tall ? "Make smaller" : "Make bigger"}>
              <ExpandIcon />
            </button>
            <button className="iconbtn" onClick={() => setOpen(false)} aria-label="Close chat" title="Close">
              <CloseIcon />
            </button>
          </div>
          {messages.length === 0 && !busy && (
            <p className="muted chat__empty">Ask about this meeting{live ? ", even while it's still going" : ""}.</p>
          )}
          {messages.map((m, i) => (
            <Bubble
              key={i}
              message={m}
              lookup={(n) => m.cites[n]}
              onCite={cite}
              onAdd={onAddToNotes && (() => onAddToNotes(m))}
            />
          ))}
          {busy && (
            <Bubble
              message={{ role: "assistant", content: answer || "…", cites: {}, created_at: "" }}
              lookup={(n) => spans[n - 1]}
              onCite={cite}
              streaming
            />
          )}
          {error && (
            <p className="chat__error" role="alert">
              {error}
            </p>
          )}
          <div ref={endRef} />
        </div>
      )}
      {hasContent && (open || (focused && messages.length === 0)) && !busy && !question.startsWith("/") && (
        <div className="chat__suggest" aria-label="Suggested questions">
          {suggestions.map((s) => (
            <button key={s} className="btn" onMouseDown={(e) => e.preventDefault()} onClick={() => ask(s)}>
              {s}
            </button>
          ))}
        </div>
      )}
      {matches.length > 0 && (
        <ul className="slashmenu slashmenu--chat" role="listbox" aria-label="Recipes">
          {matches.map((r, i) => (
            <li
              key={r.id}
              role="option"
              aria-selected={i === active}
              onMouseDown={(e) => {
                e.preventDefault();
                runRecipe(r);
              }}
            >
              <strong>/{r.slash_command}</strong> <span className="muted">{r.name}</span>
            </li>
          ))}
        </ul>
      )}
      <form
        className="askbar"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <input
          aria-label="Ask anything"
          placeholder={focused ? "Ask anything, or / for recipes" : "Ask anything"}
          value={question}
          onKeyDown={(e) => {
            if (!matches.length) return;
            if (e.key === "ArrowDown" || e.key === "ArrowUp") {
              e.preventDefault();
              setActive((a) => (a + (e.key === "ArrowDown" ? 1 : matches.length - 1)) % matches.length);
            } else if (e.key === "Tab") {
              e.preventDefault();
              setQuestion(`/${matches[Math.min(active, matches.length - 1)].slash_command} `);
            } else if (e.key === "Escape") {
              setQuestion("");
            }
          }}
          onFocus={() => {
            wantOpen.current = true;
            setFocused(true);
            if (messages.length) setOpen(true);
          }}
          onBlur={() => {
            wantOpen.current = false;
            setFocused(false);
          }}
          onClick={() => messages.length > 0 && setOpen(true)}
          onChange={(e) => {
            setQuestion(e.target.value);
            setActive(0);
          }}
          disabled={busy}
        />
        <button className="askbar__send" aria-label="Send" title="Send" disabled={busy || !question.trim()}>
          <SendIcon />
        </button>
      </form>
    </>
  );
}

function Bubble({
  message,
  lookup,
  onCite,
  onAdd,
  streaming,
}: {
  message: ChatMessage;
  /** The time span transcript line `n` had when this answer was written. */
  lookup: (n: number) => [number, number] | undefined;
  onCite: (spans: [number, number][]) => void;
  onAdd?: () => void;
  streaming?: boolean;
}) {
  const [copied, setCopied] = useState(false);
  if (message.role === "user")
    return <div className={message.label ? "chat__q chat__q--recipe" : "chat__q"}>{message.label ?? message.content}</div>;
  return (
    <div className="chat__a" aria-busy={streaming || undefined}>
      {pieces(message.content).map((p, i) => {
        if ("text" in p) return <span key={i}>{p.text}</span>;
        const hits = p.cite.map(lookup).filter((s): s is [number, number] => !!s);
        // Citations to lines that don't exist are dropped rather than shown dead.
        if (!hits.length) return null;
        return (
          <button
            key={i}
            className="cite"
            onClick={() => onCite(hits)}
            aria-label={`Show transcript lines ${p.cite.join(", ")}`}
            title="Show in transcript"
          >
            {stamp(hits[0][0])}
          </button>
        );
      })}
      {!streaming && (
        <div className="chat__actions">
          <button
            className="linkbtn"
            onClick={() =>
              navigator.clipboard.writeText(plain(message.content)).then(() => {
                setCopied(true);
                setTimeout(() => setCopied(false), 1500);
              })
            }
          >
            {copied ? "Copied" : "Copy"}
          </button>
          {onAdd && (
            <button className="linkbtn" onClick={onAdd}>
              Add to notes
            </button>
          )}
        </div>
      )}
    </div>
  );
}

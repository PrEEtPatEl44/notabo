import { useEffect, useRef, useState } from "react";
import { chat as chatApi, onChat, pieces, type ChatMessage, type Spans } from "../lib/chat";

type Span = { start_ms: number; end_ms: number };

const LIVE_SUGGESTIONS = ["What did I miss?", "What are the action items so far?"];
const AFTER_SUGGESTIONS = ["Summarize this meeting", "List the action items", "Draft a follow-up email"];

/** The "Ask anything" bar and, once used, the conversation above it. */
export function MeetingChat({
  meetingId,
  live,
  hasContent,
  onCite,
  onOpen,
}: {
  meetingId: string;
  live: boolean;
  /** There's a transcript or notes to ask about. */
  hasContent: boolean;
  onCite: (span: Span) => void;
  /** The conversation opened (the page hides the transcript so they don't overlap). */
  onOpen: () => void;
}) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  // Numbering for the answer that's streaming now (saved answers carry their own).
  const [spans, setSpans] = useState<Spans>([]);
  const [open, setOpenState] = useState(false);
  const setOpen = (v: boolean) => {
    setOpenState(v);
    if (v) onOpen();
  };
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
    endRef.current?.scrollIntoView({ block: "end" });
  }, [messages, answer, open]);

  const busy = answer !== null;
  const ask = (q: string) => {
    q = q.trim();
    if (!q || busy) return;
    setOpen(true);
    setError(null);
    setQuestion("");
    setAnswer("");
    setMessages((m) => [...m, { role: "user", content: q, cites: {}, created_at: new Date().toISOString() }]);
    chatApi.ask(meetingId, q).catch((e) => {
      setError(String(e));
      setAnswer(null);
    });
  };

  const cite = (hits: [number, number][]) => {
    if (!hits.length) return;
    setOpen(false);
    onCite({ start_ms: Math.min(...hits.map((s) => s[0])), end_ms: Math.max(...hits.map((s) => s[1])) });
  };

  const suggestions = live ? LIVE_SUGGESTIONS : AFTER_SUGGESTIONS;
  return (
    <>
      {open && (
        <div className="chat" role="log" aria-label="Chat">
          <div className="chat__head">
            <span className="section-label">Chat</span>
            <button className="linkbtn" onClick={() => setOpen(false)} aria-label="Close chat">
              Close
            </button>
          </div>
          {messages.length === 0 && !busy && (
            <p className="muted chat__empty">Ask about this meeting{live ? " — it works while it's still going" : ""}.</p>
          )}
          {messages.map((m, i) => (
            <Bubble key={i} message={m} lookup={(n) => m.cites[n]} onCite={cite} />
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
      {hasContent && (open || messages.length === 0) && !busy && (
        <div className="chat__suggest" aria-label="Suggested questions">
          {suggestions.map((s) => (
            <button key={s} className="chip chip--btn" onClick={() => ask(s)}>
              {s}
            </button>
          ))}
        </div>
      )}
      <form
        className="askbar"
        onSubmit={(e) => {
          e.preventDefault();
          ask(question);
        }}
      >
        <input
          aria-label="Ask anything"
          placeholder="Ask anything"
          value={question}
          onFocus={() => {
            wantOpen.current = true;
            if (messages.length) setOpen(true);
          }}
          onBlur={() => (wantOpen.current = false)}
          onClick={() => messages.length > 0 && setOpen(true)}
          onChange={(e) => setQuestion(e.target.value)}
          disabled={busy}
        />
      </form>
    </>
  );
}

function Bubble({
  message,
  lookup,
  onCite,
  streaming,
}: {
  message: ChatMessage;
  /** The time span transcript line `n` had when this answer was written. */
  lookup: (n: number) => [number, number] | undefined;
  onCite: (spans: [number, number][]) => void;
  streaming?: boolean;
}) {
  if (message.role === "user") return <div className="chat__q">{message.content}</div>;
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
            ↗
          </button>
        );
      })}
    </div>
  );
}

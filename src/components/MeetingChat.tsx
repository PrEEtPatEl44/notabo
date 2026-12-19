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

  useEffect(() => {
    let alive = true;
    chatApi.get(meetingId).then(
      (c) => {
        if (!alive) return;
        setMessages(c.messages);
        setSpans(c.spans);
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
    setMessages((m) => [...m, { role: "user", content: q, created_at: new Date().toISOString() }]);
    chatApi.ask(meetingId, q).catch((e) => {
      setError(String(e));
      setAnswer(null);
    });
  };

  const cite = (ids: number[]) => {
    const hits = ids.map((i) => spans[i - 1]).filter(Boolean);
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
            <Bubble key={i} message={m} onCite={cite} />
          ))}
          {busy && (
            <Bubble
              message={{ role: "assistant", content: answer || "…", created_at: "" }}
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
          onFocus={() => messages.length > 0 && setOpen(true)}
          onChange={(e) => setQuestion(e.target.value)}
          disabled={busy}
        />
      </form>
    </>
  );
}

function Bubble({
  message,
  onCite,
  streaming,
}: {
  message: ChatMessage;
  onCite: (ids: number[]) => void;
  streaming?: boolean;
}) {
  if (message.role === "user") return <div className="chat__q">{message.content}</div>;
  return (
    <div className="chat__a" aria-busy={streaming || undefined}>
      {pieces(message.content).map((p, i) =>
        "text" in p ? (
          <span key={i}>{p.text}</span>
        ) : (
          <button
            key={i}
            className="cite"
            onClick={() => onCite(p.cite)}
            aria-label={`Show transcript lines ${p.cite.join(", ")}`}
            title="Show in transcript"
          >
            ↗
          </button>
        ),
      )}
    </div>
  );
}

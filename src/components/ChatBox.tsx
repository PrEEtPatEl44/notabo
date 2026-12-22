import { Fragment, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { pieces } from "../lib/chat";
import { CloseIcon, DownIcon } from "./icons";

/**
 * The chat over a page. Closed, it's only the box to type in (`children`).
 * Open, it's one panel: buttons that stay at the top, the conversation, and
 * the same box at the bottom.
 */
export function ChatBox({
  open,
  tall,
  label,
  actions,
  sent,
  watch,
  onClose,
  log,
  children,
}: {
  open: boolean;
  tall?: boolean;
  label: string;
  actions?: ReactNode;
  /** How many questions were asked. A new one scrolls down to it. */
  sent: number;
  /** Changes whenever the conversation grows. */
  watch: unknown;
  onClose: () => void;
  log: ReactNode;
  children: ReactNode;
}) {
  return (
    <div
      className={`chatbox${open ? " chatbox--open" : ""}${open && tall ? " chatbox--tall" : ""}`}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        onClose();
        (document.activeElement as HTMLElement | null)?.blur();
      }}
    >
      {open && (
        <div className="chat__head">
          <h2>Chat</h2>
          <span className="spacer" />
          {actions}
          <button className="iconbtn" onClick={onClose} aria-label="Close chat" title="Close">
            <CloseIcon />
          </button>
        </div>
      )}
      {open && (
        <Log label={label} sent={sent} watch={watch} tall={tall}>
          {log}
        </Log>
      )}
      {children}
    </div>
  );
}

/** Follows the newest line, unless you scrolled up to read. */
function Log({ label, sent, watch, tall, children }: { label: string; sent: number; watch: unknown; tall?: boolean; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [away, setAway] = useState(false);
  useLayoutEffect(() => {
    following.current = true;
  }, [sent]);
  useLayoutEffect(() => {
    const el = ref.current!;
    if (following.current) el.scrollTop = el.scrollHeight;
  }, [sent, watch, tall]);
  return (
    <div className="chat__body">
      <div
        ref={ref}
        className="chat__log"
        role="log"
        aria-label={label}
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          following.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          setAway(!following.current);
        }}
      >
        {children}
      </div>
      {away && (
        <button
          className="chat__down"
          aria-label="Go to the latest answer"
          title="Go to the latest answer"
          onClick={() => ref.current?.scrollTo({ top: ref.current.scrollHeight, behavior: "smooth" })}
        >
          <DownIcon />
        </button>
      )}
    </div>
  );
}

/** An answer's text: paragraphs, lists, bold, and its sources drawn by `cite`. */
export function Answer({ content, cite }: { content: string; cite: (lines: number[]) => ReactNode }) {
  const inline = (line: string) =>
    // The full stop belongs to the sentence, so it goes before its sources.
    pieces(line.replace(/((?:\s*\[T\d[^\]]*\])+)\s*([.,;:!?]+)(?=\s|$)/g, "$2$1")).map((p, i) =>
      "text" in p ? (
        p.text.split(/\*\*(.+?)\*\*/).map((t, j) => (j % 2 ? <strong key={`${i}.${j}`}>{t}</strong> : t))
      ) : (
        <Fragment key={i}>{cite(p.cite)}</Fragment>
      ),
    );
  const out: ReactNode[] = [];
  let items: ReactNode[] = [];
  let numbered = 0;
  const endList = () => {
    if (!items.length) return;
    out.push(numbered ? <ol key={out.length} start={numbered}>{items}</ol> : <ul key={out.length}>{items}</ul>);
    items = [];
    numbered = 0;
  };
  for (const line of content.split("\n")) {
    const li = /^(\s*)(?:[-*•]|(\d+)[.)])\s+(?:\[[ x]\]\s+)?(.*)$/i.exec(line);
    if (li) {
      const n = Number(li[2] ?? 0);
      if (items.length && Boolean(n) !== Boolean(numbered)) endList();
      if (!items.length) numbered = n;
      items.push(<li key={items.length} className={li[1].length > 1 ? "chat__sub" : undefined}>{inline(li[3])}</li>);
      continue;
    }
    if (!line.trim()) continue;
    endList();
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    out.push(<p key={out.length}>{heading ? <strong>{inline(heading[1])}</strong> : inline(line)}</p>);
  }
  endList();
  return out;
}

export function CopyAnswer({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(t);
  }, [copied]);
  return <button onClick={() => navigator.clipboard.writeText(text).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</button>;
}

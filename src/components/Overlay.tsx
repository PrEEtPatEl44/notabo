import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";
import { dragHandle, overlay } from "../lib/overlay";
import { consent, onConsent, type ConsentPost } from "../lib/detect";
import { onLive, recording } from "../lib/recording";
import { store, type Channel } from "../lib/store";
import { Bars, isHearing } from "./Bars";

interface Line {
  channel: Channel;
  text: string;
}

/** Enough to scroll back a little; the note has everything. */
const KEEP_LINES = 40;
/** Moving the pointer this far is a drag, not a click. */
const DRAG_PX = 4;

const clock = (secs: number) => {
  const [h, m, s] = [Math.floor(secs / 3600), Math.floor(secs / 60) % 60, secs % 60];
  const pad = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
};

/** The pill above other apps while a note records; click it for the live
 *  transcript. Rust decides when it's on screen (src-tauri/src/overlay.rs). */
export function Overlay() {
  const [open, setOpen] = useState(false);
  const [noteId, setNoteId] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [paused, setPaused] = useState(false);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  const [lines, setLines] = useState<Line[]>([]);
  const [interim, setInterim] = useState<Partial<Record<Channel, string>>>({});
  const [levels, setLevels] = useState<Record<Channel, number>>({ mic: 0, system: 0 });
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const [post, setPost] = useState<ConsentPost | null>(null);

  useEffect(() => {
    let mounted = true;
    void recording.status().then((s) => {
      if (!mounted || !s) return;
      setNoteId(s.meeting_id);
      setPaused(s.paused);
      setStartedAt(Date.now() - s.elapsed_secs * 1000);
      void consent.status(s.meeting_id).then((p) => mounted && p && setPost(p));
      void store.getMeeting(s.meeting_id).then((r) => mounted && r && setTitle(r.meeting.title));
      void store.getTranscript(s.meeting_id).then((segs) => {
        // Lines that arrived while this loaded are already saved too.
        if (mounted) setLines(segs.slice(-KEEP_LINES).map((x) => ({ channel: x.channel, text: x.text })));
      });
    });
    const unlisten = onLive((e) => {
      switch (e.type) {
        case "transcript":
          setInterim((i) => ({ ...i, [e.channel]: e.is_final ? undefined : e.text }));
          if (e.is_final && e.text.trim()) {
            setLines((l) => [...l, { channel: e.channel, text: e.text }].slice(-KEEP_LINES));
            setError(null);
          }
          break;
        case "level":
          setLevels((l) => ({ ...l, [e.channel]: e.level }));
          break;
        case "state":
          setPaused(e.state === "paused");
          if (e.state === "stopped") setStopping(true);
          break;
        case "warning":
          setWarning(e.message);
          break;
        case "error":
          setError(e.message);
          break;
      }
    });
    const unlistenConsent = onConsent(setPost);
    const tick = setInterval(() => setNow(Date.now()), 500);
    return () => {
      mounted = false;
      clearInterval(tick);
      void unlisten.then((f) => f());
      void unlistenConsent.then((f) => f());
    };
  }, []);

  const expand = (v: boolean) => {
    setOpen(v);
    void overlay.expand(v);
  };
  const run = (f: () => Promise<void>) =>
    f().catch((e) => {
      setError(String(e));
      setStopping(false);
    });

  const time = startedAt === null ? "" : clock(Math.max(0, Math.floor((now - startedAt) / 1000)));
  // The note has the details and Copy message.
  const notPosted =
    post && !post.posted && post.meeting_id === noteId
      ? `The transcription message wasn’t posted in ${post.app} chat. Open the note to copy it.`
      : null;
  const problem = error ?? warning ?? notPosted;
  const bars = <Bars levels={levels} hearing={!paused && isHearing(levels)} paused={paused} />;

  if (!open)
    return (
      <PillButton label={problem ? `Show live transcript. ${problem}` : "Show live transcript"} onClick={() => expand(true)}>
        {bars}
        <span className="overlay__time">{paused ? "Paused" : time}</span>
        {problem && <span className="overlay__dot" title={problem} />}
      </PillButton>
    );

  const pending = (["system", "mic"] as Channel[]).filter((c) => interim[c]);
  return (
    <section className="overlay" aria-label="Live transcript">
      <header className="overlay__head" {...dragHandle}>
        {bars}
        <strong>{title || "Meeting"}</strong>
        <span className="overlay__time">{time}</span>
        <button className="overlay__icon" onClick={() => expand(false)} aria-label="Hide live transcript" title="Hide">
          –
        </button>
      </header>
      {problem && (
        <p className="overlay__problem" role="status">
          {problem}
        </p>
      )}
      <Lines lines={lines} pending={pending.map((c) => ({ channel: c, text: interim[c]! }))} paused={paused} />
      <footer className="overlay__foot">
        <button className="btn" disabled={stopping} onClick={() => run(() => recording.pause(!paused))}>
          {paused ? "Resume" : "Pause"}
        </button>
        <button
          className="btn"
          disabled={stopping}
          onClick={() => {
            setStopping(true);
            void run(recording.stop);
          }}
        >
          {stopping ? "Stopping…" : "Stop"}
        </button>
        <button className="btn btn--primary" disabled={!noteId || stopping} onClick={() => run(overlay.openNote)}>
          Open note
        </button>
      </footer>
    </section>
  );
}

function Lines({ lines, pending, paused }: { lines: Line[]; pending: Line[]; paused: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  // Follow new lines unless scrolled up to read.
  useEffect(() => {
    if (follow && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [lines, pending, follow]);
  return (
    <div
      ref={ref}
      className="overlay__lines"
      onScroll={(e) => {
        const el = e.currentTarget;
        setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
      }}
    >
      {lines.length + pending.length === 0 && <p className="muted">{paused ? "Paused" : "Listening…"}</p>}
      {[...lines, ...pending].map((l, i) => (
        <p key={i} className={i < lines.length ? "tline" : "tline tline--interim"} data-channel={l.channel}>
          <span className="tline__who">{l.channel === "mic" ? "Me" : "Them"}</span>
          {l.text}
        </p>
      ))}
    </div>
  );
}

/** A button that can also be dragged to move the window. */
function PillButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  const from = useRef<{ x: number; y: number } | null>(null);
  const move = (e: PointerEvent) => {
    if (!from.current || Math.hypot(e.clientX - from.current.x, e.clientY - from.current.y) < DRAG_PX) return;
    from.current = null;
    void overlay.drag();
  };
  return (
    <button
      className="overlay overlay--pill"
      aria-label={label}
      onPointerDown={(e) => (from.current = e.button === 0 ? { x: e.clientX, y: e.clientY } : null)}
      onPointerMove={move}
      onPointerUp={() => (from.current = null)}
      onClick={onClick}
    >
      {children}
    </button>
  );
}

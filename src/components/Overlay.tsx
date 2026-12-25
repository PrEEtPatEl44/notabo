import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode } from "react";
import { reminder as reminders } from "../lib/calendar";
import { consent, detect, onConsent, type CallApp, type ConsentPost } from "../lib/detect";
import { onOverlay, onOverlayMouse, overlay, type OverlayView, type Rect } from "../lib/overlay";
import { onNoteLinked } from "../lib/calendar";
import { onLive, recording, trimLine } from "../lib/recording";
import { useSpeakers, type Speaker } from "../lib/speakers";
import { store, type Channel } from "../lib/store";
import { Bars } from "./Bars";
import { CloseIcon, Logo, StopIcon } from "./icons";
import { DetectedCard, EndingCard, ReminderCard, startsIn, useNow } from "./OverlayCards";
import { useAppIcon } from "../lib/useAppIcon";
import { Transcript, type Line } from "./Transcript";

/** Enough to scroll back a little; the note has everything. */
const KEEP_LINES = 40;
/** Moving the pointer this far is a drag, not a click. */
const DRAG_PX = 4;

/** The panel, with the pill in its middle: the same sizes as in
 *  src-tauri/src/overlay.rs. */
const STAGE = { w: 720, h: 520 };
const PILL = { w: 32, h: 56 };
const ROW = { w: 224, h: 36 };
const CARD_W = 296;
/** The close button hangs over the card's corner by this much. */
const CLOSE_OUT = 8;
const LIVE = { w: 280, h: 208 };
/** Between the pill and the transcript beside it. */
const GAP = 6;

/** Long enough that passing over the pill doesn't open it. */
const OPEN_MS = 140;
/** Long enough to cross the gap, or to slip off and come back. */
const CLOSE_MS = 280;
/** A card nobody points at folds into a row after this… */
const SHOW_MS = 7_000;
/** …and right after they stop pointing at it. */
const FOLD_MS = 700;
/** The row gets small after this. */
const WAIT_MS = 20_000;
/** How long the old contents take to fade while the shape changes. */
const SWAP_MS = 200;

type Shape = "pill" | "small" | "row" | "detected" | "reminder" | "ending";
type Prompt = "detected" | "reminder" | "ending";

const clock = (secs: number) => {
  const [h, m, s] = [Math.floor(secs / 3600), Math.floor(secs / 60) % 60, secs % 60];
  const pad = (n: number) => String(n).padStart(2, "0");
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
};

/** Everything above other apps is one shape at the side of the screen: the
 *  recording pill, which turns into a card and back. Rust decides what there
 *  is to show (src-tauri/src/overlay.rs). */
export function Overlay() {
  const [view, setView] = useState<OverlayView | null>(null);
  const [over, setOver] = useState(false);
  const [dragging, setDragging] = useState(false);
  /** The card that got small because nobody touched it. */
  const [waited, setWaited] = useState<string | null>(null);
  /** The card that folded into a row. */
  const [folded, setFolded] = useState<string | null>(null);
  /** The card that has been pointed at. */
  const [seen, setSeen] = useState<string | null>(null);
  const [hold, setHold] = useState(false);

  useEffect(() => {
    let mounted = true;
    const unlisten = [onOverlay(setView), onOverlayMouse(setOver)];
    void overlay.view().then((v) => mounted && setView((now) => now ?? v));
    return () => {
      mounted = false;
      unlisten.forEach((u) => void u.then((f) => f()));
    };
  }, []);

  // What was last shown stays while it slides out or fades.
  const detected = useLast(view?.detected);
  const reminder = useLast(view?.reminder);
  const ending = useLast(view?.ending);

  const prompt: Prompt | null = view?.ending ? "ending" : view?.detected ? "detected" : view?.reminder ? "reminder" : null;
  const promptKey =
    prompt === "detected" ? `detected ${detected?.label}` : prompt === "reminder" ? `reminder ${reminder?.title} ${reminder?.start}` : prompt;
  const small = promptKey !== null && waited === promptKey;
  const row = promptKey !== null && folded === promptKey;
  const shape: Shape | null = prompt && !small ? (row ? "row" : prompt) : view?.recording ? "pill" : prompt ? "small" : null;

  // Not touching it isn't a no: it gets small and waits.
  useEffect(() => {
    if (promptKey === null) return setWaited(null);
    if (prompt === "ending" || small || over) return;
    const start = prompt === "reminder" && reminder ? Date.parse(reminder.start) - Date.now() : 0;
    const t = setTimeout(() => setWaited(promptKey), Math.max(0, start) + WAIT_MS);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [promptKey, small, over]);

  // It opens under the mouse and folds once the mouse is gone.
  const reopen = () => {
    setFolded(null);
    setWaited(null);
  };
  useEffect(() => {
    if (promptKey === null) {
      setFolded(null);
      return setSeen(null);
    }
    if (prompt === "ending") return;
    if (over) {
      setSeen(promptKey);
      // Over the pill, the mouse is there for the transcript.
      if (shape !== "row" && shape !== "small") return;
      const t = setTimeout(reopen, OPEN_MS);
      return () => clearTimeout(t);
    }
    if (row || hold || dragging) return;
    const t = setTimeout(() => setFolded(promptKey), seen === promptKey ? FOLD_MS : SHOW_MS);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [promptKey, over, shape, hold, dragging]);

  const app = prompt === "detected" ? detected?.app : prompt === "reminder" ? reminder?.app : undefined;
  const dismiss = prompt === "detected" ? detect.dismiss : prompt === "reminder" ? reminders.dismiss : null;

  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (shape !== "pill" || dragging) return setOpen(false);
    const t = setTimeout(() => setOpen(over), over ? OPEN_MS : CLOSE_MS);
    return () => clearTimeout(t);
  }, [over, shape, dragging]);

  const live = useLiveNote(view?.recording ?? false);
  const drag = () => {
    setDragging(true);
    void overlay.drag().finally(() => setDragging(false));
  };
  // What's under the mouse can go away while it's there, and then never says
  // the mouse left. So the stage looks at what it's over instead.
  const look = (e: PointerEvent) => setOver((e.target as Element).closest(".oplace, .olive") !== null);
  const mouse = {
    onPointerOver: look,
    onPointerMove: look,
    onPointerLeave: () => setOver(false),
  };

  const show = promptKey?.startsWith("detected") ? "Show the meeting that was detected" : "Show the meeting that's starting";
  const contents = (s: Shape): ReactNode => {
    switch (s) {
      case "pill":
        return (
          <PillButton
            label={["Open Notabo", live.problem].filter(Boolean).join(". ")}
            onClick={() => live.run(overlay.openNote)}
            onDrag={drag}
          >
            <Logo />
            <Bars levels={live.levels} paused={live.paused} />
            {live.problem ? <span className="opill__dot opill__dot--problem" /> : small && <span className="opill__dot" />}
          </PillButton>
        );
      case "small":
        return (
          <PillButton label={show} onClick={reopen} onDrag={drag}>
            <span className="opill__dot" />
          </PillButton>
        );
      case "row":
        return (
          <PillButton className="orow" label={show} onClick={reopen} onDrag={drag}>
            <strong>{prompt === "reminder" ? reminder?.title : detected?.label}</strong>
            {prompt === "reminder" && reminder ? <StartsIn start={reminder.start} short /> : <span>On now</span>}
          </PillButton>
        );
      case "detected":
        return detected && <DetectedCard meeting={detected} onHold={setHold} />;
      case "reminder":
        return reminder && <ReminderCard key={reminder.start} meeting={reminder} onHold={setHold} />;
      case "ending":
        return ending && <EndingCard countdown={ending} />;
    }
  };

  const side = view?.side ?? "right";
  const room = view?.room ?? STAGE.h / 2;
  return (
    <div className="stage" data-side={side} {...mouse}>
      <Surface shape={shape} side={side} room={room} open={open} onDrag={drag} app={app} over={over} onDismiss={dismiss}>
        {contents}
      </Surface>
      {view && shape === "pill" && (
        <section
          className="olive"
          data-open={open}
          aria-label="Live transcript"
          style={place(liveRect(side, room))}
        >
          {small && reminder && (
            <button className="olive__next" onClick={reopen}>
              <strong>{reminder.title}</strong>
              <StartsIn start={reminder.start} />
            </button>
          )}
          <header className="olive__head">
            <strong>{live.title || "Meeting"}</strong>
            <span className="olive__time">{live.stopping ? "Stopping…" : live.paused ? "Paused" : live.time}</span>
            {live.paused ? (
              <button className="linkbtn" disabled={live.stopping} onClick={() => live.run(() => recording.pause(false))}>
                Resume
              </button>
            ) : (
              <button className="iconbtn" disabled={live.stopping} aria-label="Stop" title="Stop" onClick={live.stop}>
                <StopIcon />
              </button>
            )}
          </header>
          {live.problem && (
            <p className="olive__problem" role="status">
              {live.problem}
            </p>
          )}
          <Lines lines={live.lines} speakers={live.speakers} interim={live.interim} paused={live.paused} />
        </section>
      )}
    </div>
  );
}

function StartsIn({ start, short }: { start: string; short?: boolean }) {
  const text = startsIn(start, useNow(1000));
  return <span>{short ? text.replace(/^Starts in /, "in ").replace(/^Starting now$/, "Now").replace(/^Started /, "") : text}</span>;
}

/** The last value that wasn't missing. */
function useLast<T>(value: T | null | undefined): T | null {
  const last = useRef<T | null>(null);
  if (value) last.current = value;
  return last.current;
}

const top = (h: number, room: number) => (STAGE.h - PILL.h) / 2 + Math.min(0, room - h);
/** The shape's outer edge stays where the pill's is. */
function shapeRect({ w, h }: { w: number; h: number }, side: OverlayView["side"], room: number): Rect {
  const outer = (STAGE.w + PILL.w) / 2;
  return { x: side === "right" ? outer - w : STAGE.w - outer, y: top(h, room), w, h };
}
function liveRect(side: OverlayView["side"], room: number): Rect {
  const pill = shapeRect(PILL, side, room);
  return { ...LIVE, x: side === "right" ? pill.x - GAP - LIVE.w : pill.x + PILL.w + GAP, y: top(LIVE.h, room) };
}
/** On the card's corner away from the side of the screen. */
const closeRect = (card: Rect, side: OverlayView["side"]): Rect => ({
  x: side === "right" ? card.x - CLOSE_OUT : card.x + card.w - 22 + CLOSE_OUT,
  y: card.y - CLOSE_OUT,
  w: 22,
  h: 22,
});
const place = ({ x, y, w, h }: Rect): CSSProperties => ({ left: x, top: y, width: w, height: h });

/** The shape itself. It slides in from its side of the screen, slides back out
 *  when there's nothing to show, and in between changes its size around
 *  contents that fade over. */
function Surface({
  shape,
  side,
  room,
  open,
  onDrag,
  app,
  over,
  onDismiss,
  children,
}: {
  shape: Shape | null;
  side: OverlayView["side"];
  room: number;
  /** The transcript is open beside it. */
  open: boolean;
  onDrag: () => void;
  /** Whose logo it carries from shape to shape. */
  app: CallApp | null | undefined;
  over: boolean;
  onDismiss: (() => Promise<void>) | null;
  children: (s: Shape) => ReactNode;
}) {
  const shown = useLast(shape);
  const [old, setOld] = useState<Shape | null>(null);
  const before = useRef<Shape | null>(null);
  useLayoutEffect(() => {
    const was = before.current;
    before.current = shape;
    // Coming in from the side, there's nothing to fade from.
    setOld(was && shape && was !== shape ? was : null);
    const t = setTimeout(() => setOld(null), SWAP_MS);
    return () => clearTimeout(t);
  }, [shape]);

  // Takes its place and size at once, and only then slides in.
  const [entered, setEntered] = useState(false);
  useEffect(() => {
    if (!shape) return setEntered(false);
    const t = setTimeout(() => setEntered(true), 30);
    return () => clearTimeout(t);
  }, [shape === null]);

  const card = shown === "detected" || shown === "reminder" || shown === "ending";
  const [cardH, setCardH] = useState(64);
  const measured = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = measured.current;
    if (!card || !el) return;
    const measure = () => setCardH(el.offsetHeight);
    measure();
    const o = new ResizeObserver(measure);
    o.observe(el);
    return () => o.disconnect();
  }, [card, shown]);

  const rect = shapeRect(card ? { w: CARD_W, h: cardH } : shown === "row" ? ROW : PILL, side, room);
  const closable = card && shown !== "ending";

  // Clicks anywhere else go to the app behind.
  const beside = liveRect(side, room);
  const solid = !shape
    ? []
    : open
      ? [rect, { ...beside, x: side === "right" ? beside.x : beside.x - GAP, w: beside.w + GAP }]
      : closable
        ? [rect, closeRect(rect, side)]
        : [rect];
  const solidKey = JSON.stringify(solid);
  useEffect(() => void overlay.solid(JSON.parse(solidKey) as Rect[]), [solidKey]);

  if (!shown) return null;
  return (
    <div
      className="oplace"
      data-in={entered && shape !== null}
      style={{ transform: `translate(${rect.x}px, ${rect.y}px)` }}
    >
      <div
        className="oshape"
        style={{ width: rect.w, height: rect.h }}
        onPointerDown={(e) => {
          if (card && e.button === 0 && !(e.target as Element).closest("button")) onDrag();
        }}
      >
        {old && (
          <div key={old} className="olayer olayer--old" inert>
            {children(old)}
          </div>
        )}
        <div key={shown} ref={measured} className="olayer" data-card={card} data-swapped={old !== null}>
          {children(shown)}
        </div>
        <Mark app={app} on={shown} />
      </div>
      {closable && onDismiss && (
        <button
          className="oclose"
          data-on={over && shape !== null}
          title="Dismiss"
          aria-label="Dismiss"
          onClick={() => void onDismiss()}
        >
          <CloseIcon />
        </button>
      )}
    </div>
  );
}

/** The logo stays one thing while the shape around it changes: it moves and
 *  grows with it, and gives way to the pill. */
function Mark({ app, on }: { app: CallApp | null | undefined; on: Shape }) {
  // Still there while the shape turns into the pill or slides out.
  const last = useRef(app);
  if (app !== undefined) last.current = app;
  const icon = useAppIcon(last.current);
  return (
    <span className="omark" data-on={on} data-app={last.current} aria-hidden>
      {icon ? <img key={icon} src={icon} alt="" draggable={false} /> : <Logo />}
    </span>
  );
}

/** The note being recorded, as it happens. */
function useLiveNote(on: boolean) {
  const [noteId, setNoteId] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [paused, setPaused] = useState(false);
  const [startedAt, setStartedAt] = useState<number | null>(null);
  const [lines, setLines] = useState<Line[]>([]);
  const speakers = useSpeakers(noteId, lines);
  const [interim, setInterim] = useState<Partial<Record<Channel, string>>>({});
  const [levels, setLevels] = useState<Record<Channel, number>>({ mic: 0, system: 0 });
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const [post, setPost] = useState<ConsentPost | null>(null);
  const now = useNow(500);

  // The overlay may have been here before the recording was.
  useEffect(() => {
    if (!on) return;
    let mounted = true;
    void recording.status().then((s) => {
      if (!mounted || !s) return;
      setNoteId(s.meeting_id);
      setPaused(s.paused);
      setStopping(false);
      setError(null);
      setStartedAt(Date.now() - s.elapsed_secs * 1000);
      void consent.status(s.meeting_id).then((p) => mounted && p && setPost(p));
      void store.getMeeting(s.meeting_id).then((r) => mounted && r && setTitle(r.meeting.title));
      void store.getTranscript(s.meeting_id).then((segs) => {
        // Lines that arrived while this loaded are already saved too.
        if (mounted) setLines(segs.slice(-KEEP_LINES));
      });
    });
    return () => {
      mounted = false;
    };
  }, [on]);

  // The calendar named it after it started.
  useEffect(() => {
    if (!noteId) return;
    const unlisten = onNoteLinked((id) => {
      if (id === noteId) void store.getMeeting(id).then((r) => r && setTitle(r.meeting.title));
    });
    return () => {
      void unlisten.then((f) => f());
    };
  }, [noteId]);

  useEffect(() => {
    const unlisten = onLive((e) => {
      switch (e.type) {
        case "transcript":
          setInterim((i) => ({ ...i, [e.channel]: e.is_final ? undefined : e.text }));
          if (e.is_final && e.text.trim()) {
            setLines((l) => [...l, e].slice(-KEEP_LINES));
            setError(null);
          }
          break;
        case "trimmed":
          setLines((l) => trimLine(l, e));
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
    return () => {
      void unlisten.then((f) => f());
      void unlistenConsent.then((f) => f());
    };
  }, []);

  const run = (f: () => Promise<void>) =>
    void f().catch((e) => {
      setError(String(e));
      setStopping(false);
    });
  const stop = () => {
    setStopping(true);
    run(recording.stop);
  };

  // The note has the details and Copy message.
  const notPosted =
    post && !post.posted && post.meeting_id === noteId
      ? post.waiting
        ? `The transcription message isn’t in ${post.app} chat yet. ${post.reason}`
        : `The transcription message wasn’t posted in ${post.app} chat. Open the note to copy it.`
      : null;
  return {
    title,
    paused,
    stopping,
    levels,
    lines,
    speakers,
    interim,
    time: startedAt === null ? "" : clock(Math.max(0, Math.floor((now - startedAt) / 1000))),
    problem: error ?? warning ?? notPosted,
    run,
    stop,
  };
}

function Lines({
  lines,
  speakers,
  interim,
  paused,
}: {
  lines: Line[];
  speakers: Speaker[];
  interim: Partial<Record<Channel, string>>;
  paused: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  // Follow new lines unless scrolled up to read.
  useEffect(() => {
    if (follow && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [lines, interim, follow]);
  return (
    <div
      ref={ref}
      className="olive__lines"
      onScroll={(e) => {
        const el = e.currentTarget;
        setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
      }}
    >
      {lines.length === 0 && !interim.mic && !interim.system && (
        <p className="muted">{paused ? "Paused" : "Listening…"}</p>
      )}
      <Transcript lines={lines} speakers={speakers} interim={interim} />
    </div>
  );
}

/** A button that can also be dragged to move the overlay. */
function PillButton({
  className = "opill",
  label,
  onClick,
  onDrag,
  children,
}: {
  className?: string;
  label: string;
  onClick: () => void;
  onDrag: () => void;
  children: ReactNode;
}) {
  const from = useRef<{ x: number; y: number } | null>(null);
  const move = (e: PointerEvent) => {
    if (!from.current || Math.hypot(e.clientX - from.current.x, e.clientY - from.current.y) < DRAG_PX) return;
    from.current = null;
    onDrag();
  };
  return (
    <button
      className={className}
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

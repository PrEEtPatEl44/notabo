import { useEffect, useState, type ReactNode } from "react";
import { reminder, type ReminderMeeting } from "../lib/calendar";
import { autoStop, detect, type CallApp, type AutoStopCountdown, type DetectedMeeting } from "../lib/detect";
import { recording } from "../lib/recording";
import { ChevronIcon } from "./icons";

/** "Remind me again", the same as SNOOZE in src-tauri/src/reminder.rs. */
const SNOOZE_MS = 2 * 60_000;

/** One action at a time, and what went wrong with it. */
function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    f()
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  return { busy, error, run };
}

export function useNow(everyMs: number) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(t);
  }, [everyMs]);
  return now;
}

export function startsIn(start: string, now: number) {
  const secs = Math.ceil((Date.parse(start) - now) / 1000);
  if (secs > 60) return `Starts in ${Math.ceil(secs / 60)} min`;
  if (secs > 0) return `Starts in ${secs} s`;
  const mins = Math.floor(-secs / 60);
  return mins < 1 ? "Starting now" : `Started ${mins} min ago`;
}

function Card({
  name,
  /** The logo is drawn by the shape itself, over this space. */
  mark = <span className="ocard__mark" />,
  small,
  title,
  side,
  error = null,
  children,
}: {
  name: string;
  mark?: ReactNode;
  small: string;
  title: string;
  /** Goes on the same line as the title. */
  side?: ReactNode;
  error?: string | null;
  children?: ReactNode;
}) {
  return (
    <div className="ocard" role="dialog" aria-label={name}>
      <div className="ocard__row">
        {mark}
        <div className="ocard__text">
          <span>{small}</span>
          <strong>{title}</strong>
        </div>
        {side}
      </div>
      {error && (
        <p className="ocard__error" role="alert">
          {error}
        </p>
      )}
      {children}
    </div>
  );
}

/** Tells the overlay not to fold a card that is working or has a problem to show. */
type Hold = (on: boolean) => void;
function useHold(on: boolean, onHold: Hold) {
  useEffect(() => {
    onHold(on);
    return () => onHold(false);
  }, [on, onHold]);
}

export function DetectedCard({ meeting, onHold }: { meeting: DetectedMeeting; onHold: Hold }) {
  const { busy, error, run } = useAction();
  useHold(busy || error !== null, onHold);
  return (
    <Card
      name="Meeting detected"
      small="Meeting detected"
      title={meeting.label}
      error={error}
      side={
        <button className="btn btn--primary" disabled={busy} onClick={() => run(detect.takeNotes)}>
          Take notes
        </button>
      }
    />
  );
}

export function ReminderCard({ meeting, onHold }: { meeting: ReminderMeeting; onHold: Hold }) {
  const { busy, error, run } = useAction();
  useHold(busy || error !== null, onHold);
  const [more, setMore] = useState(false);
  const now = useNow(1000);
  // There has to be a reminder left to come back to.
  const canSnooze = now + SNOOZE_MS < Date.parse(meeting.until);
  return (
    <Card
      name="Meeting starting"
      small={startsIn(meeting.start, now)}
      title={meeting.title}
      error={error}
    >
      <div className="ocard__actions">
        <button className="btn btn--primary" disabled={busy} onClick={() => run(() => reminder.join(true))}>
          {meeting.can_join ? "Join and take notes" : "Take notes"}
        </button>
        {(meeting.can_join || canSnooze) && (
          <button className="btn" aria-expanded={more} aria-label="More choices" onClick={() => setMore(!more)}>
            <ChevronIcon />
          </button>
        )}
      </div>
      {more && (
        <div className="ocard__more">
          {meeting.can_join && (
            <button disabled={busy} onClick={() => run(() => reminder.join(false))}>
              Join without notes
            </button>
          )}
          {canSnooze && <button onClick={() => void reminder.snooze()}>Remind me in 2 minutes</button>}
        </div>
      )}
    </Card>
  );
}

const icons = new Map<CallApp, Promise<string | null>>();
/** The call app's own logo, asked for once. */
export function useAppIcon(app: CallApp | null | undefined) {
  const [icon, setIcon] = useState<string | null>(null);
  useEffect(() => {
    setIcon(null);
    if (!app) return;
    let current = true;
    const asked = icons.get(app) ?? detect.icon(app).catch(() => null);
    icons.set(app, asked);
    void asked.then((i) => {
      // Offline, say: ask again next time.
      if (!i) icons.delete(app);
      if (current) setIcon(i);
    });
    return () => {
      current = false;
    };
  }, [app]);
  return icon;
}

/** Rust owns the deadline and stops the recording; this only shows it. */
export function EndingCard({ countdown }: { countdown: AutoStopCountdown }) {
  const { busy, error, run } = useAction();
  const [deadline, setDeadline] = useState(() => Date.now() + countdown.remaining_ms);
  useEffect(() => setDeadline(Date.now() + countdown.remaining_ms), [countdown]);
  const left = Math.max(0, deadline - useNow(250));
  const secs = Math.ceil(left / 1000);
  return (
    <Card
      name="Stopping soon"
      mark={
        <span className="ring" aria-hidden>
          <svg viewBox="0 0 36 36">
            <circle cx="18" cy="18" r="16" />
            <circle cx="18" cy="18" r="16" pathLength="1" style={{ strokeDashoffset: 1 - left / countdown.total_ms }} />
          </svg>
          {secs}
        </span>
      }
      small={countdown.message}
      title={`Stopping in ${secs} s`}
      error={error}
    >
      <div className="ocard__actions">
        <button className="btn btn--primary" onClick={() => void autoStop.keep()}>
          Keep recording
        </button>
        <button className="btn" disabled={busy} onClick={() => run(recording.stop)}>
          Stop now
        </button>
      </div>
    </Card>
  );
}

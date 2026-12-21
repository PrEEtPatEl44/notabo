import { useEffect, useState } from "react";
import { calendar, isOn, onCalendar, type CalendarEvent, type CalendarView } from "../lib/calendar";

/** Rows shown before "Show more". */
const FEW = 4;

/** The next meetings in the calendar. One click opens the meeting's note. */
export function ComingUp({
  onOpenNote,
  onOpenSettings,
}: {
  /** `start`: the meeting is on, so transcribe it. */
  onOpenNote: (id: string, start: boolean) => void;
  onOpenSettings: () => void;
}) {
  const [view, setView] = useState<CalendarView | null>(null);
  const [all, setAll] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const load = () => calendar.view().then(setView, (e) => setError(String(e)));
    load();
    const unlisten = onCalendar(load);
    // Meetings end while Home is open.
    const t = setInterval(load, 60_000);
    return () => {
      void unlisten.then((f) => f());
      clearInterval(t);
    };
  }, []);

  const open = (e: CalendarEvent) =>
    calendar.openEvent(e.id).then(
      (id) => onOpenNote(id, isOn(e)),
      (err) => setError(String(err)),
    );

  if (!view) return null;
  const shown = all ? view.upcoming : view.upcoming.slice(0, FEW);
  return (
    <section aria-label="Coming up">
      <h2 className="section-label">Coming up</h2>
      {(error ?? view.error) && (
        <p className="form-error" role="alert">
          {error ?? view.error}
        </p>
      )}
      {!view.account ? (
        <div className="notice notice--calendar">
          <span>Connect your calendar to see your meetings here.</span>
          <button className="btn btn--soft" onClick={onOpenSettings}>
            Connect calendar
          </button>
        </div>
      ) : shown.length === 0 ? (
        <p className="muted">Nothing in the next two weeks.</p>
      ) : (
        <ul className="notelist">
          {shown.map((e) => (
            <li key={e.id} className="notelist__item">
              <button className="noterow" onClick={() => void open(e)}>
                <span className="noterow__title">{e.title}</span>
                <span className={isOn(e) ? "noterow__time noterow__time--now" : "noterow__time"}>{when(e)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {view.upcoming.length > FEW && (
        <button className="linkbtn" onClick={() => setAll((v) => !v)}>
          {all ? "Show less" : "Show more"}
        </button>
      )}
    </section>
  );
}

function when(e: CalendarEvent): string {
  const start = new Date(e.start);
  if (Date.parse(e.start) <= Date.now()) return "Now";
  const time = start.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const tomorrow = new Date();
  tomorrow.setDate(tomorrow.getDate() + 1);
  if (start.toDateString() === new Date().toDateString()) return time;
  if (start.toDateString() === tomorrow.toDateString()) return `Tomorrow, ${time}`;
  return `${start.toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" })}, ${time}`;
}

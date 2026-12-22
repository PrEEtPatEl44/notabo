import { useEffect, useState } from "react";
import { calendar, isOn, onCalendar, type CalendarEvent, type CalendarView } from "../lib/calendar";

/** Today and tomorrow in the calendar. One click opens the event's note. */
export function ComingUp({
  onOpenNote,
  onOpenSettings,
}: {
  /** `start`: the meeting is on, so transcribe it. */
  onOpenNote: (id: string, start: boolean) => void;
  onOpenSettings: () => void;
}) {
  const [view, setView] = useState<CalendarView | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const load = () => calendar.view().then(setView, (e) => setError(String(e)));
    load();
    const unlisten = onCalendar(load);
    // Events end, and the day changes, while Home is open.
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
      ) : (
        <div className="agenda">
          {twoDays(view.upcoming).map(({ date, name, events }) => (
            <section key={name} className="agenda__day" aria-label={name}>
              <div className="agenda__date">
                <span className="agenda__number">{date.getDate()}</span>
                <span>
                  {date.toLocaleDateString([], { month: "short" })}
                  <br />
                  <span className="agenda__weekday">{date.toLocaleDateString([], { weekday: "short" })}</span>
                </span>
              </div>
              {events.length === 0 ? (
                <p className="agenda__none">{name === "Today" ? "Nothing else today" : "Nothing tomorrow"}</p>
              ) : (
                <ul className="agenda__events">
                  {events.map((e) => (
                    <li key={e.id}>
                      <button className="agenda__event" data-on={isOn(e)} onClick={() => void open(e)}>
                        <span className="agenda__title">{e.title}</span>
                        <span className="agenda__time">{timeRange(e)}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          ))}
        </div>
      )}
    </section>
  );
}

/** What's left of today, and tomorrow. */
function twoDays(upcoming: CalendarEvent[]) {
  const now = new Date();
  const midnight = (days: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + days);
  return ["Today", "Tomorrow"].map((name, i) => ({
    name,
    date: midnight(i),
    // Something still on since yesterday is part of today.
    events: upcoming.filter((e) => {
      const start = Math.max(Date.parse(e.start), now.getTime());
      return start >= midnight(i).getTime() && start < midnight(i + 1).getTime();
    }),
  }));
}

const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });
const timeRange = (e: CalendarEvent) => time.formatRange(new Date(e.start), new Date(e.end));

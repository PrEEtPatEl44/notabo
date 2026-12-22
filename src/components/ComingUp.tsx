import { useEffect, useState } from "react";
import { calendar, isOn, onCalendar, type CalendarEvent, type CalendarView } from "../lib/calendar";
import { CalendarIcon } from "./icons";
import { StatusIcon } from "./StatusIcon";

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
  const problem = error ?? view.error;
  return (
    <section aria-label="Coming up">
      {problem && (
        <p className="alert alert--list" role="alert">
          {problem}
        </p>
      )}
      {!view.account ? (
        <div className="notice">
          <CalendarIcon />
          <span>Connect your calendar to see your meetings here.</span>
          <button className="btn" onClick={onOpenSettings}>
            Connect calendar
          </button>
        </div>
      ) : (
        twoDays(view.upcoming).map(({ name, label, events }) => (
          <section key={name} aria-label={name}>
            <h2 className="group">
              {label}
              {events.length > 0 && <span className="group__count">{events.length}</span>}
            </h2>
            {events.length === 0 ? (
              <p className="group__none">{name === "Today" ? "Nothing else today" : "Nothing tomorrow"}</p>
            ) : (
              <ul className="rows">
                {events.map((e) => (
                  <li key={e.id} className="rowitem">
                    <button className="row" onClick={() => void open(e)}>
                      <StatusIcon status={isOn(e) ? "soon" : "upcoming"} />
                      <span className="row__title">{e.title}</span>
                      {isOn(e) ? (
                        <span className="tag">Take notes</span>
                      ) : (
                        <span className="row__who">{guests(e)}</span>
                      )}
                      <span className="row__time">{timeRange(e)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        ))
      )}
    </section>
  );
}

/** "Dana, Sam and 3 more". */
function guests(e: CalendarEvent): string {
  const names = e.attendees.map((a) => a.name ?? a.email.split("@")[0]);
  if (names.length <= 2) return names.join(", ");
  return `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`;
}

/** What's left of today, and tomorrow. */
function twoDays(upcoming: CalendarEvent[]) {
  const now = new Date();
  const midnight = (days: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime();
  return [
    ["Today", "Upcoming today"],
    ["Tomorrow", "Tomorrow"],
  ].map(([name, label], i) => ({
    name,
    label,
    // Something still on since yesterday is part of today.
    events: upcoming.filter((e) => {
      const start = Math.max(Date.parse(e.start), now.getTime());
      return start >= midnight(i) && start < midnight(i + 1);
    }),
  }));
}

const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });
const timeRange = (e: CalendarEvent) => time.formatRange(new Date(e.start), new Date(e.end));

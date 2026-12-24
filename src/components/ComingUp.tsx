import { useEffect, useState } from "react";
import { calendar, isOn, nameOf, onCalendar, platformName, type CalendarEvent, type CalendarView } from "../lib/calendar";
import { CalendarIcon } from "./icons";
import { duration, someNames } from "../lib/meetings";
import { initial } from "../lib/speakers";

/** What's left of today, and tomorrow, side by side. One click opens an event's note. */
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
        <p className="alert" role="alert">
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
        <div className="days">
          {twoDays(view.upcoming).map(({ name, date, events }) => (
            <section key={name} aria-label={name}>
              <h2>
                {name} <span>{date}</span>
              </h2>
              {events.length === 0 && <p>{name === "Today" ? "Nothing else today" : "No meetings tomorrow"}</p>}
              <ul>
                {events.map((e) => (
                  <li key={e.id}>
                    <button className="event" data-row data-on={isOn(e) || undefined} onClick={() => void open(e)}>
                      <span className="event__text">
                        <span className="event__title">{e.title}</span>
                        <span className="event__who">{[e.platform && platformName(e.platform), e.attendees.length ? someNames(e.attendees.map(nameOf)) : duration(e.start, e.end)]
                            .filter(Boolean)
                            .join(" · ")}</span>
                      </span>
                      <span className="event__at">{isOn(e) ? startsIn(e) : time.format(new Date(e.start))}</span>
                      {isOn(e) ? (
                        <span className="btn btn--primary">Take notes</span>
                      ) : (
                        <span className="faces" aria-hidden>
                          {e.attendees.slice(0, 4).map((a, i) => (
                            <span key={a.email} className="avatar" data-voice={(i % 5) + 1}>
                              {initial(nameOf(a))}
                            </span>
                          ))}
                        </span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}
    </section>
  );
}

/** "Now" or "In 5 min". */
function startsIn(e: CalendarEvent): string {
  const mins = Math.ceil((Date.parse(e.start) - Date.now()) / 60_000);
  return mins <= 0 ? "Now" : `In ${mins} min`;
}

/** What's left of today, and tomorrow. */
function twoDays(upcoming: CalendarEvent[]) {
  const now = new Date();
  const midnight = (days: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime();
  return ["Today", "Tomorrow"].map((name, i) => ({
    name,
    date: new Date(midnight(i)).toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" }),
    // Something still on since yesterday is part of today.
    events: upcoming.filter((e) => {
      const start = Math.max(Date.parse(e.start), now.getTime());
      return start >= midnight(i) && start < midnight(i + 1);
    }),
  }));
}

const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });

import { useEffect, useState } from "react";
import { calendar, isOn, onCalendar, type CalendarEvent, type CalendarView } from "../lib/calendar";
import { CalendarIcon } from "./icons";
import { initial } from "../lib/speakers";

/** The next meeting, then the rest of today and tomorrow. One click opens an event's note. */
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
  const days = twoDays(view.upcoming);
  // The one to get ready for: a meeting with people, not time set aside.
  const next = days.flatMap((d) => d.events).find(isMeeting);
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
        <>
          {next && (
            <article className="next" aria-label="Next meeting">
              <div className="next__text">
                <span className="next__when" data-on={isOn(next)}>
                  {startsIn(next)}
                </span>
                <h2>{next.title}</h2>
                <span className="next__meta">
                  {timeRange(next)}
                  {next.attendees.length > 0 && (
                    <>
                      <span className="faces" aria-hidden>
                        {next.attendees.slice(0, 4).map((a, i) => (
                          <span key={a.email} className="avatar" data-voice={(i % 5) + 1}>
                            {initial(nameOf(a))}
                          </span>
                        ))}
                      </span>
                      {guests(next)}
                    </>
                  )}
                </span>
              </div>
              <button
                className={isOn(next) ? "btn btn--primary btn--lg" : "btn btn--lg"}
                aria-label={`${isOn(next) ? "Take notes" : "Prepare"}: ${next.title}`}
                onClick={() => void open(next)}
              >
                {isOn(next) ? "Take notes" : "Prepare"}
              </button>
            </article>
          )}
          {days.map(({ name, date, events }) => {
            const rest = events.filter((e) => e !== next);
            return (
              <section key={name} aria-label={name}>
                <h2 className="day">
                  {name} <span>{date}</span>
                </h2>
                {rest.length === 0 ? (
                  <p className="day__none">
                    {events.length ? "Nothing after that" : name === "Today" ? "Nothing else today" : "Nothing tomorrow"}
                  </p>
                ) : (
                  <ul className="rows">
                    {rest.map((e) => (
                      <li key={e.id} className="rowitem">
                        <button className="row" onClick={() => void open(e)}>
                          <span className="row__title">{e.title}</span>
                          <span className="row__at">{time.format(new Date(e.start))}</span>
                          <span className="row__who">{guests(e)}</span>
                          <span className="row__time">{length(e)}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            );
          })}
        </>
      )}
    </section>
  );
}

const isMeeting = (e: CalendarEvent) => e.link !== null || e.attendees.length > 0;
const nameOf = (a: CalendarEvent["attendees"][number]) => a.name ?? a.email.split("@")[0];

/** "Now", "In 5 min", "In 2 h" or "Tomorrow". */
function startsIn(e: CalendarEvent): string {
  const start = new Date(e.start);
  const mins = Math.ceil((start.getTime() - Date.now()) / 60_000);
  if (mins <= 0) return "Now";
  if (mins < 60) return `In ${mins} min`;
  if (start.getDate() !== new Date().getDate()) return "Tomorrow";
  return mins % 60 && mins < 180 ? `In ${Math.floor(mins / 60)} h ${mins % 60} min` : `In ${Math.round(mins / 60)} h`;
}

/** "30 min", "1 h", "1 h 30 min". */
function length(e: CalendarEvent): string {
  const mins = Math.round((Date.parse(e.end) - Date.parse(e.start)) / 60_000);
  const h = Math.floor(mins / 60);
  return [h && `${h} h`, mins % 60 && `${mins % 60} min`].filter(Boolean).join(" ");
}

/** "Dana, Sam and 3 more". */
function guests(e: CalendarEvent): string {
  const names = e.attendees.map(nameOf);
  if (names.length <= 2) return names.join(", ");
  return `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`;
}

/** What's left of today, and tomorrow. */
function twoDays(upcoming: CalendarEvent[]) {
  const now = new Date();
  const midnight = (days: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime();
  return ["Today", "Tomorrow"].map((name, i) => ({
    name,
    date: new Date(midnight(i)).toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" }),
    // Something still on since yesterday is part of today.
    events: upcoming.filter((e) => {
      const start = Math.max(Date.parse(e.start), now.getTime());
      return start >= midnight(i) && start < midnight(i + 1);
    }),
  }));
}

const time = new Intl.DateTimeFormat([], { hour: "numeric", minute: "2-digit" });
const timeRange = (e: CalendarEvent) => time.formatRange(new Date(e.start), new Date(e.end));

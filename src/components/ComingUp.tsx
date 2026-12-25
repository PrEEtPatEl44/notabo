import { useEffect, useState } from "react";
import { calendar, isOn, onCalendar, type CalendarEvent, type CalendarView } from "../lib/calendar";
import { CalendarIcon, RedoIcon } from "./icons";
import { PlatformIcon } from "./PlatformIcon";

/** The calendar, kept current while Home is open. */
export function useComingUp() {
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

  const [refresh, setRefresh] = useState<"busy" | "done" | null>(null);
  useEffect(() => {
    if (refresh !== "done") return;
    const t = setTimeout(() => setRefresh(null), 2500);
    return () => clearTimeout(t);
  }, [refresh]);
  const readNow = async () => {
    setRefresh("busy");
    try {
      await calendar.refresh();
      const latest = await calendar.view();
      setView(latest);
      setError(null);
      setRefresh(latest.error ? null : "done");
    } catch (e) {
      setError(String(e));
      setRefresh(null);
    }
  };

  return { view, error, setError, refresh, readNow };
}

/** Reads the calendar at once; nothing to show without one. */
export function RefreshCalendar({ coming: { view, refresh, readNow } }: { coming: ReturnType<typeof useComingUp> }) {
  if (!view?.account) return null;
  return (
    <>
      <span role="status">{refresh === "done" && "Up to date"}</span>
      <button className="iconbtn" aria-label="Refresh calendar" title="Refresh calendar" aria-busy={refresh === "busy"} disabled={refresh === "busy"} onClick={() => void readNow()}>
        <RedoIcon />
      </button>
    </>
  );
}

/** What's left of today, then tomorrow. One click opens an event's note. */
export function ComingUp({
  coming: { view, error, setError },
  onOpenNote,
  onOpenSettings,
}: {
  coming: ReturnType<typeof useComingUp>;
  /** `start`: the meeting is on, so transcribe it. */
  onOpenNote: (id: string, start: boolean) => void;
  onOpenSettings: () => void;
}) {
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
            <section key={name} className="day" aria-label={name}>
              <h2 className="day__label">
                {name} <span>{date}</span>
              </h2>
              {events.length === 0 && <p>{name === "Today" ? "Nothing else today" : "No meetings"}</p>}
              <ul>
                {events.map((e) => (
                  <li key={e.id}>
                    <button className="row" data-row data-on={isOn(e) || undefined} onClick={() => void open(e)}>
                      <span className="row__text">
                        <span className="row__title">{e.title}</span>
                        <span className="row__sub">{[time.format(new Date(e.start)), isOn(e) && startsIn(e)].filter(Boolean).join(" · ")}</span>
                      </span>
                      <PlatformIcon platform={e.platform} event />
                      {isOn(e) && <span className="btn btn--primary">Take notes</span>}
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

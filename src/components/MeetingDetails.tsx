import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { calendar, nameOf, onNoteLinked, platformName, type CalendarEvent, type NoteDetails, type Reply } from "../lib/calendar";
import { clockTime, dayLabel } from "../lib/meetings";
import { initial, voice, type Speaker } from "../lib/speakers";
import { useMenu } from "../lib/useMenu";
import { CallIcon, ChevronIcon, CloseIcon, LinkIcon, PlaceIcon, RepeatIcon } from "./icons";

/** What the calendar knows about a note, kept up to date. */
export function useDetails(id: string): NoteDetails | null {
  const [details, setDetails] = useState<NoteDetails | null>(null);
  useEffect(() => {
    let live = true;
    const load = () => calendar.details(id).then((d) => live && setDetails(d), () => {});
    load();
    const unlisten = onNoteLinked((changed) => changed === id && load());
    return () => {
      live = false;
      void unlisten.then((f) => f());
    };
  }, [id]);
  return details;
}

/** When it was planned, and by how much it ran over. */
export function Planned({ event, end }: { event: CalendarEvent; end: number | null }) {
  const over = end === null ? 0 : Math.round((end - Date.parse(event.end)) / 60_000);
  return (
    <span className="prop">
      <span className="prop__gap" />
      <span className="prop__note">
        Planned {clockTime(event.start)} – {clockTime(event.end)}
        {over > 0 && over < 600 && (
          <>
            <br />
            Ran {over} min over
          </>
        )}
      </span>
    </span>
  );
}

/** Where it was, with the event it's from. */
export function EventDetails({ id, details, onOpenNote }: { id: string; details: NoteDetails; onOpenNote: (id: string) => void }) {
  const { event, platform, previous } = details;
  return (
    <>
      {platform && (
        <span className="prop">
          <CallIcon />
          {platformName(platform)}
        </span>
      )}
      {event?.place && (
        <span className="prop">
          <PlaceIcon />
          {event.place}
        </span>
      )}
      {event?.series &&
        (previous ? (
          <button className="prop prop--btn" title={previous.title} onClick={() => onOpenNote(previous.id)}>
            <RepeatIcon />
            Previous: {dayLabel(new Date(previous.started_at))}
          </button>
        ) : (
          <span className="prop">
            <RepeatIcon />
            Repeats
          </span>
        ))}
      <EventMenu id={id} event={event} />
    </>
  );
}

/** Which event the note is about, and choosing another. */
function EventMenu({ id, event }: { id: string; event: CalendarEvent | null }) {
  const { open, setOpen, ref } = useMenu();
  const [choices, setChoices] = useState<CalendarEvent[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const toggle = () => {
    setOpen(!open);
    if (open) return;
    setError(null);
    setChoices(null);
    calendar.choices(id).then(setChoices, (e) => setError(String(e)));
  };
  const choose = (to: string | null) => {
    calendar.choose(id, to).then(
      () => setOpen(false),
      (e) => setError(String(e)),
    );
  };
  return (
    <div className="props__menu" ref={ref}>
      <button
        className="prop prop--btn"
        aria-label={event ? `Calendar event: ${event.title}` : "Link to a calendar event"}
        aria-haspopup="menu"
        aria-expanded={open}
        title={event ? "The calendar event this note is about" : undefined}
        onClick={toggle}
      >
        <LinkIcon />
        <span className="prop__cut">{event ? event.title : "Link an event"}</span>
        <ChevronIcon />
      </button>
      {open && (
        <div className="menu" role="menu" aria-label="Calendar event">
          {error && <p className="menu__none">{error}</p>}
          {choices?.length === 0 && <p className="menu__none">No calendar events around that day</p>}
          {choices?.map((e) => (
            <button key={e.id} role="menuitemradio" aria-checked={e.id === event?.id} onClick={() => choose(e.id)}>
              <span className="menu__two">
                {e.title}
                <small>
                  {dayLabel(new Date(e.start))}, {clockTime(e.start)}
                </small>
              </span>
            </button>
          ))}
          {event && (
            <div className="menu__group">
              <button role="menuitem" onClick={() => choose(null)}>
                <CloseIcon />
                Not about this event
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

const REPLIES: Record<Reply, string> = { accepted: "Accepted", declined: "Declined", maybe: "Maybe", none: "No answer" };

/** Who was heard, me first, then who else was invited. */
export function People({ heard, speakers, event }: { heard: string[]; speakers: Speaker[]; event: CalendarEvent | null }) {
  const invited = (event?.attendees ?? []).map((a) => ({ key: a.email, name: nameOf(a), reply: a.reply }));
  const all = [
    ...heard.map((name) => ({ key: name, name, reply: invited.find((i) => i.name === name)?.reply ?? null })),
    ...invited.filter((i) => !heard.includes(i.name)),
  ];
  if (all.length === 0) return null;
  return (
    <section className="props__part" aria-label="People">
      <h2 className="props__label">People</h2>
      {all.map((p) => (
        <span className="prop" key={p.key}>
          <span className="avatar" data-voice={heard.includes(p.name) ? voice(p.name, speakers) : undefined} aria-hidden>
            {initial(p.name)}
          </span>
          <span className="prop__cut">{p.name}</span>
          {p.reply && <span className="prop__note">{REPLIES[p.reply]}</span>}
        </span>
      ))}
      {event?.organizer && <p className="prop__note">Organized by {event.organizer === "You" ? "you" : event.organizer}</p>}
    </section>
  );
}

/** What the invitation says it's about. Its text is only ever shown as text. */
export function Agenda({ event }: { event: CalendarEvent | null }) {
  const [all, setAll] = useState(false);
  if (!event?.agenda && !event?.attachments.length) return null;
  const long = (event.agenda?.length ?? 0) > 240 || (event.agenda?.split("\n").length ?? 0) > 8;
  return (
    <section className="props__part agenda" aria-label="Agenda">
      <h2 className="props__label">Agenda</h2>
      {event.agenda && (
        <p className="agenda__text" data-cut={(long && !all) || undefined}>
          {event.agenda}
        </p>
      )}
      {long && (
        <button className="linkbtn" onClick={() => setAll(!all)}>
          {all ? "Show less" : "Show all"}
        </button>
      )}
      {event.attachments.map((a) => (
        <button key={a.url} className="prop prop--btn" title={a.url} onClick={() => void openUrl(a.url)}>
          <LinkIcon />
          <span className="prop__cut">{a.title}</span>
        </button>
      ))}
    </section>
  );
}

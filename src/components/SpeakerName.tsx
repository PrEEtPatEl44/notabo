import { useState } from "react";
import { speakers, type Candidate, type Speaker } from "../lib/speakers";
import { useMenu } from "../lib/useMenu";

/** A speaker's name in the transcript. Click it to say who it is, for the
 *  whole meeting. */
export function SpeakerName({ meetingId, speaker }: { meetingId: string; speaker: Speaker }) {
  const { open, setOpen, ref } = useMenu();
  const [people, setPeople] = useState<Candidate[]>([]);
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);

  const show = () => {
    setTyped("");
    setError(null);
    setOpen(!open);
    speakers.candidates(meetingId).then(setPeople, () => {});
  };
  const save = (person: string | null, name: string | null) =>
    speakers.name(meetingId, speaker.label, person, name).then(
      () => setOpen(false),
      (e) => setError(String(e)),
    );

  const text = typed.trim();
  const same = (p: Candidate) => p.name.toLowerCase() === text.toLowerCase();
  // The people in this meeting, or anyone I've met once I start typing.
  const shown = text ? people.filter((p) => p.name.toLowerCase().includes(text.toLowerCase())) : people.filter((p) => p.here);
  const isNew = text !== "" && !people.some(same);

  return (
    <span className="who" ref={ref as React.RefObject<HTMLSpanElement>}>
      <button className="who__name" title="Say who this is" aria-haspopup="dialog" aria-expanded={open} onClick={show}>
        {speaker.name}
      </button>
      {open && (
        <div className="menu" role="dialog" aria-label={`Who is ${speaker.name}?`}>
          <input
            className="who__input"
            autoFocus
            aria-label="Name"
            placeholder="Name"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && text) void save(people.find(same)?.id ?? null, text);
            }}
          />
          {shown.slice(0, 6).map((p) => (
            <button key={p.id} onClick={() => save(p.id, null)}>
              {p.name}
            </button>
          ))}
          {isNew && <button onClick={() => save(null, text)}>Add “{text}”</button>}
          {speaker.named && !text && (
            <div className="menu__group">
              <button onClick={() => save(null, null)}>Remove name</button>
            </div>
          )}
          {error && (
            <p className="who__error" role="alert">
              {error}
            </p>
          )}
        </div>
      )}
    </span>
  );
}

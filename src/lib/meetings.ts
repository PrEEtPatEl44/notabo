// The notes shown in the sidebar, on Home and in the ⌘K menu.
import { useCallback, useEffect, useState } from "react";
import { onNoteLinked } from "./calendar";
import { onLive, recording } from "./recording";
import { onNotesChanged, store, type MeetingSummary, type Voices } from "./store";

export interface Meetings {
  /** Newest first; null until loaded. */
  notes: MeetingSummary[] | null;
  trash: MeetingSummary[];
  /** Who spoke in each note, by its id. */
  voices: Record<string, Voices>;
  /** The note being recorded now. */
  recordingId: string | null;
}

export function useMeetings(): Meetings {
  const [notes, setNotes] = useState<MeetingSummary[] | null>(null);
  const [trash, setTrash] = useState<MeetingSummary[]>([]);
  const [voices, setVoices] = useState<Record<string, Voices>>({});
  const [recordingId, setRecordingId] = useState<string | null>(null);
  const load = useCallback(() => {
    store.listMeetings(200).then(setNotes, () => setNotes([]));
    store.listTrash().then(setTrash, () => setTrash([]));
    store.voices().then(setVoices, () => setVoices({}));
    recording.status().then((s) => setRecordingId(s?.meeting_id ?? null), () => setRecordingId(null));
  }, []);
  useEffect(() => {
    load();
    const off = [onLive((e) => e.type === "state" && load()), onNoteLinked(load)];
    const offNotes = onNotesChanged(load);
    return () => {
      offNotes();
      off.forEach((o) => void o.then((f) => f()));
    };
  }, [load]);
  return { notes, trash, voices, recordingId };
}

/** "30 min", "1 h", "1 h 30 min"; nothing for less than a minute. */
export function duration(start: string, end: string): string {
  const mins = Math.round((Date.parse(end) - Date.parse(start)) / 60_000);
  const h = Math.floor(mins / 60);
  return [h && `${h} h`, mins % 60 && `${mins % 60} min`].filter(Boolean).join(" ");
}

/** "Dana, Sam and 3 more". */
export function someNames(names: string[]): string {
  if (names.length <= 2) return names.join(", ");
  return `${names.slice(0, 2).join(", ")} and ${names.length - 2} more`;
}

export function dayLabel(d: Date): string {
  const today = new Date();
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((start(today) - start(d)) / 86_400_000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  return d.toLocaleDateString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    ...(d.getFullYear() !== today.getFullYear() ? { year: "numeric" } : {}),
  });
}

export function clockTime(iso: string): string {
  return new Date(iso).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** Groups newest-first notes by day label, keeping order. */
export function byDay(notes: MeetingSummary[]): [string, MeetingSummary[]][] {
  const groups: [string, MeetingSummary[]][] = [];
  for (const n of notes) {
    const label = dayLabel(new Date(n.started_at));
    const last = groups[groups.length - 1];
    if (last && last[0] === label) last[1].push(n);
    else groups.push([label, [n]]);
  }
  return groups;
}

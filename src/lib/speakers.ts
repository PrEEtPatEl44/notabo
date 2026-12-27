// Who the other voices in a meeting are (crates/notabo-store, `speakers`).
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { onNoteLinked } from "./calendar";
import type { Channel } from "./store";

export interface Speaker {
  /** The label on its transcript lines ("" when they have none). */
  label: string;
  /** The person, "Speaker 2", or "Them" when there's only one voice. */
  name: string;
  person_id: string | null;
  /** You said who this is (it isn't a guess). */
  named: boolean;
}

export interface Candidate {
  id: string;
  name: string;
  /** In this meeting: invited, or already named. */
  here: boolean;
}

export const speakers = {
  list: (id: string) => invoke<Speaker[]>("get_speakers", { id }),
  candidates: (id: string) => invoke<Candidate[]>("speaker_candidates", { id }),
  /** Someone known, or a new name; neither takes the name back. */
  name: (id: string, label: string, person: string | null, name: string | null) =>
    invoke<void>("name_speaker", { id, label, person, name }),
};

type Said = { channel: Channel; speaker?: string | null };

/** The meeting's speakers, kept up to date as new voices are heard. */
export function useSpeakers(id: string | null, lines: Said[]): Speaker[] {
  const [list, setList] = useState<Speaker[]>([]);
  // As JSON, so a voice without a label isn't the same as nobody yet.
  const heard = JSON.stringify([...new Set(lines.filter((l) => l.channel === "system").map((l) => l.speaker ?? ""))]);
  const load = useCallback(() => {
    if (id) speakers.list(id).then(setList, () => {});
  }, [id]);
  useEffect(load, [load, heard]);
  useEffect(() => {
    const mine = (changed: string) => changed === id && load();
    const off = [listen<string>("speakers", (e) => mine(e.payload)), onNoteLinked(mine)];
    return () => off.forEach((o) => void o.then((f) => f()));
  }, [id, load]);
  return list;
}

/** Who said a line. */
export function who(line: Said, list: Speaker[]): string {
  if (line.channel === "mic") return "Me";
  return list.find((s) => s.label === (line.speaker ?? ""))?.name ?? "Them";
}

/** A steady colour number per voice: 0 is me, then the others in order. */
export function voice(name: string, list: Speaker[]): number {
  if (name === "Me") return 0;
  const names = [...new Set(list.map((s) => s.name))];
  return (Math.max(0, names.indexOf(name)) % 5) + 1;
}

export const initial = (name: string) => (/^Speaker (\d+)$/.exec(name)?.[1] ?? name.slice(0, 1)).toUpperCase();

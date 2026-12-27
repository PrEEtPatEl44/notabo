// Typed wrappers for the store commands in src-tauri/src/commands.rs.
// Tests replace these calls with mockIPC from @tauri-apps/api/mocks.
import { invoke } from "@tauri-apps/api/core";
import type { Platform } from "./calendar";

export type Channel = "mic" | "system";

export interface Meeting {
  id: string;
  title: string;
  started_at: string;
  ended_at: string | null;
  platform: Platform | null;
  kind: string | null;
  calendar_event_id: string | null;
  template_id: string | null;
}

export interface MeetingSummary {
  id: string;
  title: string;
  started_at: string;
  ended_at: string | null;
  deleted_at: string | null;
  /** Where the call was: as detected, or else as planned. */
  platform: Platform | null;
}

export type SourceRef =
  | { kind: "transcript"; start_ms: number; end_ms: number }
  | { kind: "raw_note"; line: number };

export interface NoteBlock {
  text: string;
  ai_generated: boolean;
  sources: SourceRef[];
}

export interface MeetingRecord {
  meeting: Meeting;
  raw_notes: string;
  enhanced_notes: NoteBlock[] | null;
  enhanced_edited: boolean;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
}

export interface TranscriptSegment {
  meeting_id: string;
  channel: Channel;
  speaker: string | null;
  person_id: string | null;
  start_ms: number;
  end_ms: number;
  text: string;
  is_final: boolean;
}

export interface SearchHit {
  meeting_id: string;
  field: "title" | "notes" | "enhanced" | "transcript";
  /** Matching text with the hit wrapped in [ ]. */
  snippet: string;
}

const listeners = new Set<() => void>();
/** Calls back when a note is made, renamed, trashed or restored here. */
export function onNotesChanged(f: () => void): () => void {
  listeners.add(f);
  return () => void listeners.delete(f);
}
export async function changing<T>(p: Promise<T>): Promise<T> {
  const r = await p;
  listeners.forEach((f) => f());
  return r;
}

export const store = {
  createMeeting: (title: string) => changing(invoke<Meeting>("create_meeting", { title })),
  getMeeting: (id: string) => invoke<MeetingRecord | null>("get_meeting", { id }),
  listMeetings: (limit = 50, offset = 0) =>
    invoke<MeetingSummary[]>("list_meetings", { limit, offset }),
  /** Who was in each meeting, besides you, as far as their names are known. */
  whoWasIn: () => invoke<Record<string, string[]>>("who_was_in"),
  renameMeeting: (id: string, title: string) => changing(invoke<void>("rename_meeting", { id, title })),
  /** Old notes without a real name that say enough to get one. */
  countUnnamed: () => invoke<number>("count_unnamed"),
  /** Names them by AI; how many got a name. */
  nameOldNotes: () => changing(invoke<number>("name_old_notes")),
  setRawNotes: (id: string, notes: string) => invoke<void>("set_raw_notes", { id, notes }),
  getTranscript: (id: string) => invoke<TranscriptSegment[]>("get_transcript", { id }),
  search: (query: string, limit = 20) => invoke<SearchHit[]>("search", { query, limit }),
  trashMeeting: (id: string) => changing(invoke<void>("trash_meeting", { id })),
  restoreMeeting: (id: string) => changing(invoke<void>("restore_meeting", { id })),
  listTrash: () => invoke<MeetingSummary[]>("list_trash"),
  emptyTrash: () => changing(invoke<number>("empty_trash")),
};

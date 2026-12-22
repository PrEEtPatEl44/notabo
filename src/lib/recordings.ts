// Typed wrappers for the saved-audio commands in src-tauri/src/recordings.rs.
// The audio stays on this Mac; the player reads it through Tauri's asset protocol.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface RecordingFile {
  /** Absolute path on this Mac. */
  path: string;
  /** Where the take starts on the note's transcript timeline. */
  offset_ms: number;
}

export const recordings = {
  list: (id: string) => invoke<RecordingFile[]>("list_recordings", { id }),
  reveal: (id: string) => invoke<void>("reveal_recording", { id }),
};

/** A URL the <audio> element can play. Tests serve data: URLs as they are. */
export function playable(path: string): string {
  return /^(data|blob|https?):/.test(path) ? path : convertFileSrc(path);
}

/** A take of note `id` was just saved. */
export function onRecordingSaved(handler: (id: string) => void): Promise<UnlistenFn> {
  return listen<string>("recordings", (e) => handler(e.payload));
}

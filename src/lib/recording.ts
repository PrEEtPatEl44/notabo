// Typed wrappers for the recording commands in src-tauri/src/commands.rs,
// and the "recording" event they emit (src-tauri/src/recording.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { changing, type Channel } from "./store";

export type RecordingState = "recording" | "paused" | "stopped";

export type LiveEvent =
  | {
      type: "transcript";
      meeting_id: string;
      channel: Channel;
      speaker: string | null;
      start_ms: number;
      end_ms: number;
      text: string;
      is_final: boolean;
    }
  /** What's left of a "Me" line once the call's echo is taken out; empty: remove it. */
  | { type: "trimmed"; meeting_id: string; start_ms: number; text: string }
  | { type: "level"; channel: Channel; level: number }
  | { type: "state"; meeting_id: string; state: RecordingState }
  | { type: "warning"; message: string | null }
  | { type: "error"; message: string };

export interface RecordingStatus {
  meeting_id: string;
  paused: boolean;
  elapsed_secs: number;
}

export const recording = {
  start: (id: string) => invoke<void>("start_recording", { id }),
  pause: (paused: boolean) => invoke<void>("pause_recording", { paused }),
  stop: () => invoke<void>("stop_recording"),
  discard: () => changing(invoke<void>("discard_recording")),
  status: () => invoke<RecordingStatus | null>("recording_status"),
};

export function onLive(handler: (e: LiveEvent) => void): Promise<UnlistenFn> {
  return listen<LiveEvent>("recording", (e) => handler(e.payload));
}

/** Lines with one of the user's own cut down to what they said. */
export function trimLine<L extends { channel: Channel; start_ms: number; text: string }>(
  lines: L[],
  e: { start_ms: number; text: string },
): L[] {
  return lines.flatMap((l) => {
    if (l.channel !== "mic" || l.start_ms !== e.start_ms) return [l];
    return e.text ? [{ ...l, text: e.text }] : [];
  });
}

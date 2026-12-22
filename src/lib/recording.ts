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

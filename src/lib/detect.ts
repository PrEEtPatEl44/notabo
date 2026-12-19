// Typed wrappers for the call-detection commands in src-tauri/src/detect.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface DetectedMeeting {
  /** "Zoom", "Google Meet", or "a call in Firefox". */
  label: string;
}

export const detect = {
  current: () => invoke<DetectedMeeting | null>("detected_meeting"),
  takeNotes: () => invoke<void>("take_notes_for_detected"),
  dismiss: () => invoke<void>("dismiss_detected"),
};

/** The detector opened a note for a call ("Take notes"). */
export function onOpenNote(handler: (id: string) => void): Promise<UnlistenFn> {
  return listen<string>("open-note", (e) => handler(e.payload));
}

/** A new call was detected while the prompt was already open. */
export function onDetected(handler: () => void): Promise<UnlistenFn> {
  return listen("detected", () => handler());
}

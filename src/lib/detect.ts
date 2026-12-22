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

export interface AutoStopCountdown {
  /** "Zoom call ended", "Nothing heard for 15 minutes". */
  message: string;
  remaining_ms: number;
}

export const autoStop = {
  countdown: () => invoke<AutoStopCountdown | null>("auto_stop_countdown"),
  keep: () => invoke<void>("keep_recording"),
};

/** The countdown started again (the window was already open). */
export function onAutoStop(handler: () => void): Promise<UnlistenFn> {
  return listen("autostop", () => handler());
}

/** How posting "this meeting is being transcribed" in the call's chat went. */
export interface ConsentPost {
  meeting_id: string;
  /** "Zoom" or "Google Meet". */
  app: string;
  message: string;
  posted: boolean;
  /** Why it wasn't posted. */
  reason: string | null;
  /** Porridge isn't allowed to use Accessibility yet. */
  needs_permission: boolean;
}

export const consent = {
  status: (id: string) => invoke<ConsentPost | null>("consent_status", { id }),
};

export function onConsent(handler: (post: ConsentPost) => void): Promise<UnlistenFn> {
  return listen<ConsentPost>("consent", (e) => handler(e.payload));
}

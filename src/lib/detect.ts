// Typed wrappers for the call-detection commands in src-tauri/src/detect.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface DetectedMeeting {
  /** "Zoom", "Google Meet", or "a call in Firefox". */
  label: string;
  app: CallApp;
}

/** The apps in src-tauri/src/app_icon.rs. */
export type CallApp = "zoom" | "google_meet" | "teams" | "slack" | "chrome" | "arc" | "edge" | "brave" | "safari" | "firefox";

export const detect = {
  takeNotes: () => invoke<void>("take_notes_for_detected"),
  dismiss: () => invoke<void>("dismiss_detected"),
  /** The app's own logo, as an image address. */
  icon: (of: CallApp) => invoke<string | null>("app_icon", { of }),
};

/** The detector opened a note for a call ("Take notes"). */
export function onOpenNote(handler: (id: string) => void): Promise<UnlistenFn> {
  return listen<string>("open-note", (e) => handler(e.payload));
}

export interface AutoStopCountdown {
  /** "Zoom call ended", "Nothing heard for 15 minutes". */
  message: string;
  remaining_ms: number;
  total_ms: number;
}

export const autoStop = {
  keep: () => invoke<void>("keep_recording"),
};

/** How posting "this meeting is being transcribed" in the call's chat went. */
export interface ConsentPost {
  meeting_id: string;
  /** "Zoom" or "Google Meet". */
  app: string;
  message: string;
  posted: boolean;
  /** Not posted yet, but it will be once `reason` is out of the way. */
  waiting: boolean;
  /** Why it isn't posted. */
  reason: string | null;
  /** Notabo isn't allowed to use the call's app yet. */
  needs_permission: boolean;
}

export const consent = {
  status: (id: string) => invoke<ConsentPost | null>("consent_status", { id }),
  /** Has macOS ask about letting Notabo use the call's app. */
  allow: () => invoke<void>("allow_call_apps"),
};

export function onConsent(handler: (post: ConsentPost) => void): Promise<UnlistenFn> {
  return listen<ConsentPost>("consent", (e) => handler(e.payload));
}

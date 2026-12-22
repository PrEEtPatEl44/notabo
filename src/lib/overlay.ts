// Typed wrappers for the overlay's commands in src-tauri/src/overlay.rs and
// panel.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ReminderMeeting } from "./calendar";
import type { AutoStopCountdown, DetectedMeeting } from "./detect";

/** What the overlay has to show right now. */
export interface OverlayView {
  /** The side of the screen it sticks to. */
  side: "left" | "right";
  /** From the pill's top down to the lowest it may go. */
  room: number;
  /** A note is recording and Notabo isn't in front. */
  recording: boolean;
  detected: DetectedMeeting | null;
  reminder: ReminderMeeting | null;
  ending: AutoStopCountdown | null;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const overlay = {
  view: () => invoke<OverlayView>("overlay_view"),
  /** Where clicks are for us; anywhere else they go to the app behind. */
  solid: (areas: Rect[]) => invoke<void>("overlay_solid", { areas }),
  openNote: () => invoke<void>("open_recording_note"),
  /** Moves the overlay with the mouse until its button is released. */
  drag: () => invoke<void>("drag_popup"),
};

export function onOverlay(handler: (view: OverlayView) => void): Promise<UnlistenFn> {
  return listen<OverlayView>("overlay", (e) => handler(e.payload));
}

/** The mouse came over the shape, or left it. */
export function onOverlayMouse(handler: (over: boolean) => void): Promise<UnlistenFn> {
  return listen<boolean>("overlay-mouse", (e) => handler(e.payload));
}

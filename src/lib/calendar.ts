// Typed wrappers for the calendar commands in src-tauri/src/calendar.rs.
// Google's tokens stay in Rust and the Keychain.
import type { CallApp } from "./detect";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface CalendarEvent {
  id: string;
  title: string;
  start: string;
  end: string;
  link: string | null;
  attendees: { name: string | null; email: string }[];
}

export interface CalendarView {
  /** The connected account's email. */
  account: string | null;
  error: string | null;
  /** Events that haven't ended, soonest first. */
  upcoming: CalendarEvent[];
}

export const calendar = {
  view: () => invoke<CalendarView>("calendar_view"),
  /** Opens Google in the browser; resolves once the events are here. */
  connect: () => invoke<void>("connect_calendar"),
  disconnect: () => invoke<void>("disconnect_calendar"),
  /** The meeting's note, made if there isn't one yet. */
  openEvent: (id: string) => invoke<string>("open_event", { id }),
};

/** The events, the account or the sync's state changed. */
export function onCalendar(handler: () => void): Promise<UnlistenFn> {
  return listen("calendar", () => handler());
}

/** A note that just started was matched to its calendar event. */
export function onNoteLinked(handler: (id: string) => void): Promise<UnlistenFn> {
  return listen<string>("note-linked", (e) => handler(e.payload));
}

/** A meeting close enough to its start that opening it means it's on. */
export const isOn = (e: CalendarEvent, now = Date.now()) =>
  (e.link !== null || e.attendees.length > 0) &&
  now >= Date.parse(e.start) - 15 * 60_000 && now < Date.parse(e.end);

export interface ReminderMeeting {
  title: string;
  start: string;
  /** There's a call to join. */
  can_join: boolean;
  /** Whose logo to show; null for Notabo's own. */
  app: CallApp | null;
  /** When the reminder goes away by itself. */
  until: string;
}

export const reminder = {
  /** Opens the call and, with `takeNotes`, starts the meeting's note. */
  join: (takeNotes: boolean) => invoke<void>("join_reminder", { takeNotes }),
  dismiss: () => invoke<void>("dismiss_reminder"),
  /** Asks again in 2 minutes. */
  snooze: () => invoke<void>("snooze_reminder"),
};

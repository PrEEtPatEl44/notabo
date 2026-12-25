// Typed wrappers for the calendar commands in src-tauri/src/calendar.rs.
// Google's tokens stay in Rust and the Keychain.
import type { CallApp } from "./detect";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { MeetingSummary } from "./store";

export type Reply = "accepted" | "declined" | "maybe" | "none";
export type Platform = "zoom" | "google_meet" | "teams" | "slack" | "phone" | "in_person" | "other";

export interface Attendee {
  name: string | null;
  email: string;
  reply: Reply | null;
}

export interface CalendarEvent {
  id: string;
  title: string;
  start: string;
  end: string;
  link: string | null;
  attendees: Attendee[];
  /** The recurring event this is one of. */
  series: string | null;
  /** "You", or their name. */
  organizer: string | null;
  platform: Platform | null;
  place: string | null;
  /** The description as plain text, without dial-in codes. */
  agenda: string | null;
  attachments: { title: string; url: string }[];
}

/** What the calendar and the detected call say about a note. */
export interface NoteDetails {
  event: CalendarEvent | null;
  platform: Platform | null;
  /** The last note about the same recurring meeting. */
  previous: MeetingSummary | null;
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
  /** Reads the calendar now; resolves once that's done, also if it failed (see `view().error`). */
  refresh: () => invoke<void>("refresh_calendar"),
  /** Opens Google in the browser; resolves once the events are here. */
  connect: () => invoke<void>("connect_calendar"),
  disconnect: () => invoke<void>("disconnect_calendar"),
  /** The meeting's note, made if there isn't one yet. */
  openEvent: (id: string) => invoke<string>("open_event", { id }),
  details: (id: string) => invoke<NoteDetails>("note_details", { id }),
  /** Events around the note's time, closest first. */
  choices: (id: string) => invoke<CalendarEvent[]>("event_choices", { id }),
  /** Says which event a note is about; null: none. */
  choose: (id: string, event: string | null) => invoke<void>("choose_event", { id, event }),
};

const PLATFORMS: Record<Platform, string> = {
  zoom: "Zoom", google_meet: "Google Meet", teams: "Teams", slack: "Slack", phone: "Phone call", in_person: "In person", other: "Online",
};
export const platformName = (p: Platform) => PLATFORMS[p];

/** "Dana", or "Lee Wong" for lee.wong@example.com. */
export const nameOf = (a: Attendee) =>
  a.name ??
  (a.email.split("@")[0].split(/[^\p{L}]+/u).filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join(" ") || a.email);

/** The events, the account or the sync's state changed. */
export function onCalendar(handler: () => void): Promise<UnlistenFn> {
  return listen("calendar", () => handler());
}

/** What a note's event or call says about it changed; it may have a new name. */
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

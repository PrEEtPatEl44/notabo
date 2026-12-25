import type { ReactNode } from "react";
import { platformName, type Platform } from "../lib/calendar";
import { CalendarIcon, CallIcon, NotesIcon, PhoneIcon, PlaceIcon } from "./icons";

/** Where a meeting is, as a small tile. Drawn for Notabo, in each app's own colours. */
export function PlatformIcon({ platform, event }: { platform: Platform | null; /** Without a place: something in the calendar, not a note. */ event?: boolean }) {
  return (
    <span className="platform" data-platform={platform ?? undefined} role="img" aria-label={platform ? platformName(platform) : event ? "Event" : "Note"} title={platform ? platformName(platform) : undefined}>
      {platform ? GLYPHS[platform] : event ? <CalendarIcon /> : <NotesIcon />}
    </span>
  );
}

const GLYPHS: Record<Platform, ReactNode> = {
  zoom: (
    <svg viewBox="0 0 20 20" fill="currentColor">
      <rect x="2.5" y="5.5" width="10" height="9" rx="2.4" />
      <path d="m13.6 9 3-2.1a.6.600 0 0 1 .9.500v5.200a.6.600 0 0 1-.9.500l-3-2.100Z" />
    </svg>
  ),
  google_meet: (
    <svg viewBox="0 0 20 20">
      <path d="M2 8h4v4.500H2Z" fill="#2f7de9" />
      <path d="M6 4v4H2Z" fill="#e5463b" />
      <path d="M6 4h6.500a1 1 0 0 1 1 1v3H6Z" fill="#f5b912" />
      <path d="M2 12.500h11.500V15a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1Z" fill="#24a657" />
      <path d="m13.500 8.800 3.600-2.900a.550.550 0 0 1 .900.430v7.340a.550.550 0 0 1-.900.430l-3.600-2.900Z" fill="#168a45" />
    </svg>
  ),
  teams: <b>T</b>,
  slack: <b>#</b>,
  phone: <PhoneIcon />,
  in_person: <PlaceIcon />,
  other: <CallIcon />,
};

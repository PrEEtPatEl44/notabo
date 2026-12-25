import type { ReactNode } from "react";
import { platformName, type Platform } from "../lib/calendar";
import type { CallApp } from "../lib/detect";
import { useAppIcon } from "../lib/useAppIcon";
import { CalendarIcon, CallIcon, NotesIcon, PhoneIcon, PlaceIcon } from "./icons";

/** Where a meeting is: the call app's own logo, as in the pop-ups, or a plain icon. */
export function PlatformIcon({ platform, event }: { platform: Platform | null; /** Without a platform: something in the calendar, not a note. */ event?: boolean }) {
  const logo = useAppIcon(platform && APPS.find((a) => a === platform));
  const name = platform ? platformName(platform) : event ? "Event" : "Note";
  if (logo) return <img className="platform" data-platform={platform} src={logo} alt={name} title={name} draggable={false} />;
  return (
    <span className="platform platform--plain" role="img" aria-label={name} title={platform ? name : undefined}>
      {(platform && PLAIN[platform]) ?? (platform ? <CallIcon /> : event ? <CalendarIcon /> : <NotesIcon />)}
    </span>
  );
}

const APPS = ["zoom", "google_meet", "teams", "slack"] as const satisfies readonly (Platform & CallApp)[];
const PLAIN: Partial<Record<Platform, ReactNode>> = { phone: <PhoneIcon />, in_person: <PlaceIcon /> };

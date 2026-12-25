// Simple stroke icons, drawn for Notabo (no third-party icon assets).
import type { SVGProps } from "react";

const base: SVGProps<SVGSVGElement> = {
  viewBox: "0 0 16 16",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.4,
  strokeLinecap: "round",
  strokeLinejoin: "round",
};

/** The app's mark (src-tauri/icons/logo.svg): an "n" that carries like sound. */
export const Logo = () => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" aria-hidden="true">
    <path d="M3 20.5V12a9 9 0 0 1 18 0v8.5M8 20.5V12a4 4 0 0 1 8 0v8.5" />
  </svg>
);

export const SidebarIcon = () => (
  <svg {...base}><rect x="2" y="3" width="12" height="10" rx="2" /><path d="M6.2 3v10" /></svg>
);
export const ChatIcon = () => (
  <svg {...base}><path d="M2.5 7.5a5 4.5 0 0 1 5-4.5h1a5 4.5 0 0 1 0 9H6l-2.6 1.7.4-2.6A4.4 4.4 0 0 1 2.5 7.5Z" /></svg>
);
export const ExpandIcon = () => (
  <svg {...base}><path d="M9.5 3H13v3.5M13 3 9 7M6.5 13H3V9.5M3 13l4-4" /></svg>
);
export const HomeIcon = () => (
  <svg {...base}><path d="M2.5 7 8 2.5 13.5 7v6a.5.5 0 0 1-.5.5H9.5V10h-3v3.5H3a.5.5 0 0 1-.5-.5Z" /></svg>
);
export const PeopleIcon = () => (
  <svg {...base}><circle cx="6" cy="5.5" r="2.2" /><path d="M2 13c.4-2.2 2-3.5 4-3.5s3.6 1.3 4 3.5" /><path d="M10.5 3.6a2.2 2.2 0 0 1 0 4M12 9.8c1 .5 1.7 1.6 2 3.2" /></svg>
);
export const RecipeIcon = () => (
  <svg {...base}><path d="M4 2.5h6.5L13 5v8.5H4Z" /><path d="M6.5 7.5h4M6.5 10h4" /></svg>
);
export const SettingsIcon = () => (
  <svg {...base} strokeWidth={1.3}><path d="M6.6 3.5L6.8 1.8L9.2 1.8L9.4 3.5L10.2 3.8L11.5 2.8L13.2 4.5L12.2 5.8L12.5 6.6L14.2 6.8L14.2 9.2L12.5 9.4L12.2 10.2L13.2 11.5L11.5 13.2L10.2 12.2L9.4 12.5L9.2 14.2L6.8 14.2L6.6 12.5L5.8 12.2L4.5 13.2L2.8 11.5L3.8 10.2L3.5 9.4L1.8 9.2L1.8 6.8L3.5 6.6L3.8 5.8L2.8 4.5L4.5 2.8L5.8 3.8Z" /><circle cx="8" cy="8" r="2" /></svg>
);
export const SearchIcon = () => (
  <svg {...base} width={14} height={14}><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3 3" /></svg>
);
export const PlusIcon = () => (
  <svg {...base} width={14} height={14}><path d="M8 3v10M3 8h10" /></svg>
);
export const NotesIcon = () => (
  <svg {...base}><rect x="3" y="2.5" width="10" height="11" rx="1.5" /><path d="M5.5 6h5M5.5 8.5h5M5.5 11h2.5" /></svg>
);
export const ChevronIcon = () => (
  <svg {...base} width={10} height={10}><path d="m4 6 4 4 4-4" /></svg>
);
export const MoreIcon = () => (
  <svg {...base} fill="currentColor" stroke="none"><circle cx="3.5" cy="8" r="1.2" /><circle cx="8" cy="8" r="1.2" /><circle cx="12.5" cy="8" r="1.2" /></svg>
);
export const CopyIcon = () => (
  <svg {...base}><rect x="5.5" y="5.5" width="8" height="8" rx="1.5" /><path d="M10.5 5.5V4A1.5 1.5 0 0 0 9 2.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5" /></svg>
);
export const RedoIcon = () => (
  <svg {...base}><path d="M13 8a5 5 0 1 1-1.5-3.6" /><path d="M13 2.5V5h-2.5" /></svg>
);
export const StopIcon = () => (
  <svg {...base} fill="currentColor" stroke="none"><rect x="4" y="4" width="8" height="8" rx="1.5" /></svg>
);
export const OpenIcon = () => (
  <svg {...base}><path d="M6 3H3.5a.5.5 0 0 0-.5.5v9a.5.5 0 0 0 .5.5h9a.5.5 0 0 0 .5-.5V10" /><path d="M9 3h4v4M13 3 7.5 8.5" /></svg>
);
export const CloseIcon = () => (
  <svg {...base}><path d="m4 4 8 8M12 4l-8 8" /></svg>
);
export const TrashIcon = () => (
  <svg {...base}><path d="M2.5 4.5h11M6 4.5V3a.5.5 0 0 1 .5-.5h3a.5.5 0 0 1 .5.5v1.5M4 4.5l.6 8.1a1 1 0 0 0 1 .9h4.8a1 1 0 0 0 1-.9l.6-8.1" /></svg>
);
export const CalendarIcon = () => (
  <svg {...base}><rect x="2.5" y="3.5" width="11" height="10" rx="2" /><path d="M2.5 6.8h11M5.5 2v2.5M10.5 2v2.5" /></svg>
);
export const ClockIcon = () => (
  <svg {...base}><circle cx="8" cy="8" r="5.8" /><path d="M8 4.8V8l2.2 1.4" /></svg>
);
export const ServerIcon = () => (
  <svg {...base}><rect x="2.5" y="3" width="11" height="4.2" rx="1.2" /><rect x="2.5" y="8.8" width="11" height="4.2" rx="1.2" /><path d="M5 5.1h.01M5 10.9h.01" /></svg>
);
export const SendIcon = () => (
  <svg {...base} strokeWidth={1.7}><path d="M8 12.5v-9M4.2 7.2 8 3.5l3.8 3.7" /></svg>
);
export const DownIcon = () => (
  <svg {...base} strokeWidth={1.7}><path d="M8 3.5v9M3.8 8.8 8 12.5l4.2-3.7" /></svg>
);
export const CrumbIcon = () => (
  <svg {...base} className="crumb__sep"><path d="m6.5 5 3 3-3 3" /></svg>
);
export const CallIcon = () => (
  <svg {...base}><rect x="1.8" y="4" width="8.4" height="8" rx="1.8" /><path d="m10.2 7.2 4-2.2v6l-4-2.2" /></svg>
);
export const PlaceIcon = () => (
  <svg {...base}><path d="M8 14s4.5-4.2 4.5-7.5a4.5 4.5 0 0 0-9 0C3.5 9.800 8 14 8 14Z" /><circle cx="8" cy="6.5" r="1.5" /></svg>
);
export const RepeatIcon = () => (
  <svg {...base}><path d="M3 7.500V6a2 2 0 0 1 2-2h7.500M10.500 2l2 2-2 2M13 8.500V10a2 2 0 0 1-2 2H3.500M5.500 14l-2-2 2-2" /></svg>
);
export const LinkIcon = () => (
  <svg {...base}><path d="M6.500 9.500 9.500 6.500M7.500 4.500l1-1a2.800 2.800 0 0 1 4 4l-1 1M8.500 11.500l-1 1a2.800 2.800 0 0 1-4-4l1-1" /></svg>
);
export const PhoneIcon = () => (
  <svg {...base}><path d="M5.600 2.500H3.500a1 1 0 0 0-1 1.100 10.500 10.500 0 0 0 9.900 9.900 1 1 0 0 0 1.100-1v-2.100l-2.900-1.100-1.300 1.300a8 8 0 0 1-3.900-3.900l1.300-1.300Z" /></svg>
);

// Simple stroke icons, drawn for Porridge (no third-party icon assets).
import type { SVGProps } from "react";

const base: SVGProps<SVGSVGElement> = {
  viewBox: "0 0 16 16",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.4,
  strokeLinecap: "round",
  strokeLinejoin: "round",
};

/** The app's logo (src-tauri/icons/logo.svg): the same colours in light and dark. */
export const Logo = () => (
  <svg viewBox="100 100 824 824" aria-hidden="true">
    <rect x="100" y="100" width="824" height="824" rx="186" fill="#f6f2e9" />
    <rect x="208" y="584" width="608" height="184" rx="30" fill="#f0b02c" transform="rotate(-4 512 676)" />
    <path d="M376 300V680M376 474A136 136 0 0 1 648 474V680" fill="none" stroke="#2b2a27" strokeWidth="108" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

export const HomeIcon = () => (
  <svg {...base}><path d="M2.5 7 8 2.5 13.5 7v6a.5.5 0 0 1-.5.5H9.5V10h-3v3.5H3a.5.5 0 0 1-.5-.5Z" /></svg>
);
export const BriefcaseIcon = () => (
  <svg {...base}><rect x="2" y="5" width="12" height="8.5" rx="1.5" /><path d="M5.5 5V3.5a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1V5M2 9h12" /></svg>
);
export const PeopleIcon = () => (
  <svg {...base}><circle cx="6" cy="5.5" r="2.2" /><path d="M2 13c.4-2.2 2-3.5 4-3.5s3.6 1.3 4 3.5" /><path d="M10.5 3.6a2.2 2.2 0 0 1 0 4M12 9.8c1 .5 1.7 1.6 2 3.2" /></svg>
);
export const RecipeIcon = () => (
  <svg {...base}><path d="M4 2.5h6.5L13 5v8.5H4Z" /><path d="M6.5 7.5h4M6.5 10h4" /></svg>
);
export const SettingsIcon = () => (
  <svg {...base}><circle cx="8" cy="8" r="2" /><path d="M8 1.8v1.6M8 12.6v1.6M14.2 8h-1.6M3.4 8H1.8M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1M12.4 12.4l-1.1-1.1M4.7 4.7 3.6 3.6" /></svg>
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
export const SparkIcon = () => (
  <svg {...base}><path d="M8 2.5c.5 3.2 2.3 5 5.5 5.5-3.2.5-5 2.3-5.5 5.5-.5-3.2-2.3-5-5.5-5.5 3.2-.5 5-2.3 5.5-5.5Z" /></svg>
);
export const SpeechIcon = () => (
  <svg {...base}><path d="M3.5 3h9a1 1 0 0 1 1 1v5.5a1 1 0 0 1-1 1H8L5 13v-2.5H3.5a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1Z" /><path d="M5.5 5.8h5M5.5 7.9h3" /></svg>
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
export const CheckIcon = () => (
  <svg {...base}><path d="m3.5 8.5 3 3 6-7" /></svg>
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
export const BowlIcon = () => (
  <svg {...base}><path d="M2.5 8h11a5.5 5.5 0 0 1-3.5 5.1H6A5.5 5.5 0 0 1 2.5 8Z" /><path d="M6 5.5c0-1 1-1.2 1-2.5M9.5 5.5c0-1 1-1.2 1-2.5" /></svg>
);

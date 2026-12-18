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

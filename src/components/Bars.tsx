import type { Channel } from "../lib/store";

/** Three bars that move with the louder side of the call. */
export function Bars({ levels, hearing, paused }: { levels: Record<Channel, number>; hearing: boolean; paused: boolean }) {
  const l = Math.max(levels.mic, levels.system);
  const h = (k: number) => (paused ? 4 : Math.max(4, Math.round(4 + 10 * Math.min(1, l * k))));
  return (
    <span className="bars" data-live={!paused} data-hearing={hearing} aria-hidden>
      <span style={{ height: h(0.8) }} />
      <span style={{ height: h(1.2) }} />
      <span style={{ height: h(1) }} />
    </span>
  );
}

/** Loud enough to count as someone speaking. */
export const isHearing = (levels: Record<Channel, number>) => Math.max(levels.mic, levels.system) > 0.15;

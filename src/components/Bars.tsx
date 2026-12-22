import type { Channel } from "../lib/store";

/** Three bars that move with the louder side of the call. */
export function Bars({ levels, paused }: { levels: Record<Channel, number>; paused: boolean }) {
  const l = Math.max(levels.mic, levels.system);
  const h = (k: number) => (paused ? 4 : Math.max(4, Math.round(4 + 10 * Math.min(1, l * k))));
  return (
    <span className="bars" data-live={!paused} aria-hidden>
      <span style={{ height: h(0.8) }} />
      <span style={{ height: h(1.2) }} />
      <span style={{ height: h(1) }} />
    </span>
  );
}

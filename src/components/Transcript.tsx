import { Fragment } from "react";
import type { Channel } from "../lib/store";

export interface Line {
  channel: Channel;
  text: string;
  start_ms: number;
  end_ms: number;
}

/** A stretch of the transcript, such as a note's source. */
export type Span = { start_ms: number; end_ms: number };

const stamp = (ms: number) => {
  const [m, s] = [Math.floor(ms / 60_000), Math.floor(ms / 1000) % 60];
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
};

/** The conversation: each speaker's name once, then what they said in a row.
 *  `interim` is what's being said now. */
export function Transcript({
  lines,
  interim,
  highlight,
}: {
  lines: Line[];
  interim: Partial<Record<Channel, string>>;
  highlight?: Span | null;
}) {
  const marked = (l: Line) => !!highlight && l.start_ms < highlight.end_ms && highlight.start_ms < l.end_ms;
  const saying = (["system", "mic"] as Channel[]).filter((c) => interim[c]);
  const all = [
    ...lines.map((l) => ({ ...l, now: false })),
    ...saying.map((channel) => ({ channel, text: interim[channel]!, start_ms: 0, end_ms: 0, now: true })),
  ];
  return (
    <>
      {all.map((l, i) => {
        const first = i === 0 || all[i - 1].channel !== l.channel;
        return (
          <Fragment key={l.now ? `now-${l.channel}` : i}>
            {first && (
              <span className="tline__who" data-channel={l.channel}>
                {l.channel === "mic" ? "Me" : "Them"}
              </span>
            )}
            <p
              className={`tline${l.now ? " tline--interim" : marked(l) ? " tline--source" : ""}`}
              data-channel={l.channel}
              data-time={first && !l.now ? stamp(l.start_ms) : undefined}
            >
              {l.text}
            </p>
          </Fragment>
        );
      })}
    </>
  );
}

import { Fragment } from "react";
import { initial, voice, who, type Speaker } from "../lib/speakers";
import type { Channel } from "../lib/store";
import { SpeakerName } from "./SpeakerName";

export interface Line {
  channel: Channel;
  speaker?: string | null;
  text: string;
  start_ms: number;
  end_ms: number;
}

/** A stretch of the transcript, such as a note's source. */
export type Span = { start_ms: number; end_ms: number };

export const stamp = (ms: number) => {
  const [m, s] = [Math.floor(ms / 60_000), Math.floor(ms / 1000) % 60];
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
};

/** The conversation: each speaker's name once, then what they said in a row.
 *  `interim` is what's being said now. With `meetingId`, the other people's
 *  names can be clicked to say who they are. */
export function Transcript({
  lines,
  speakers,
  interim,
  highlight,
  meetingId,
}: {
  lines: Line[];
  speakers: Speaker[];
  interim: Partial<Record<Channel, string>>;
  highlight?: Span | null;
  meetingId?: string;
}) {
  const marked = (l: Line) => !!highlight && l.start_ms < highlight.end_ms && highlight.start_ms < l.end_ms;
  const saying = (["system", "mic"] as Channel[]).filter((c) => interim[c]);
  const names = new Set(speakers.map((s) => s.name));
  const all = [
    ...lines.map((l) => ({ ...l, who: who(l, speakers), now: false })),
    ...saying.map((channel) => ({
      channel,
      speaker: null,
      text: interim[channel]!,
      // Not known until the line is final, unless there's one voice.
      who: channel === "mic" ? "Me" : names.size === 1 ? [...names][0] : "Them",
      start_ms: 0,
      end_ms: 0,
      now: true,
    })),
  ];
  return (
    <>
      {all.map((l, i) => {
        const prev = all[i - 1];
        const first = !prev || prev.channel !== l.channel || (!l.now && prev.who !== l.who);
        const speaker = l.now ? undefined : speakers.find((s) => s.label === (l.speaker ?? ""));
        return (
          <Fragment key={l.now ? `now-${l.channel}` : i}>
            {first && (
              <span
                className="tline__who"
                data-voice={voice(l.who, speakers)}
                data-initial={initial(l.who)}
                data-at={l.now ? undefined : stamp(l.start_ms)}
              >
                {meetingId && speaker && l.channel === "system" ? (
                  <SpeakerName meetingId={meetingId} speaker={speaker} />
                ) : (
                  l.who
                )}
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

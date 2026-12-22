import type { Voices } from "../lib/store";
import { NotesIcon } from "./icons";

/** A note's own picture: a bar per part of the meeting, in the colour of who spoke. */
export function VoiceTile({ voices }: { voices?: Voices }) {
  return (
    <span className="tile" aria-hidden>
      {voices?.bars.length ? (
        voices.bars.map((b, i) => (
          <i key={i} data-voice={b.voice === 0 ? 0 : ((b.voice - 1) % 5) + 1} style={{ height: Math.round(6 + b.level * 14) }} />
        ))
      ) : (
        <NotesIcon />
      )}
    </span>
  );
}

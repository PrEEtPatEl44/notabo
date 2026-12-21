import { useEffect, useState } from "react";
import { onRecordingSaved, playable, recordings, type RecordingFile } from "../lib/recordings";

/** The note's saved audio (Settings › Save meeting audio), one player per take. */
export function NoteAudio({ meetingId }: { meetingId: string }) {
  const [takes, setTakes] = useState<RecordingFile[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    const load = () => recordings.list(meetingId).then((t) => alive && setTakes(t), () => {});
    load();
    const unlisten = onRecordingSaved((id) => id === meetingId && load());
    return () => {
      alive = false;
      void unlisten.then((f) => f());
    };
  }, [meetingId]);

  if (takes.length === 0) return null;
  return (
    <section className="note__audio" aria-label="Meeting audio">
      {takes.map((t, i) => (
        <div className="note__take" key={t.path}>
          {takes.length > 1 && <span className="muted">Part {i + 1}</span>}
          <audio controls preload="metadata" src={playable(t.path)} aria-label={`Audio part ${i + 1}`} />
        </div>
      ))}
      <button
        className="linkbtn"
        onClick={() => recordings.reveal(meetingId).then(() => setError(null), (e) => setError(String(e)))}
      >
        Show in Finder
      </button>
      {error && <span role="alert">{error}</span>}
    </section>
  );
}

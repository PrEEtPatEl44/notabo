import { useCallback, useEffect, useRef, useState } from "react";
import { store, type Channel, type TranscriptSegment } from "../lib/store";
import { onLive, recording, type RecordingState } from "../lib/recording";

interface Line {
  channel: Channel;
  text: string;
  start_ms: number;
}

/** How long "Started by mistake? Discard" stays offered. */
const DISCARD_WINDOW_MS = 30_000;

export function NotePage({ meetingId }: { meetingId: string }) {
  const [title, setTitle] = useState("");
  const [notes, setNotes] = useState<string | null>(null);
  const [lines, setLines] = useState<Line[]>([]);
  const [interim, setInterim] = useState<Partial<Record<Channel, string>>>({});
  const [state, setState] = useState<RecordingState>("stopped");
  const [levels, setLevels] = useState<Record<Channel, number>>({ mic: 0, system: 0 });
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showTranscript, setShowTranscript] = useState(false);
  const [canDiscard, setCanDiscard] = useState(false);
  const [discarded, setDiscarded] = useState(false);

  // Load the note, its saved transcript, and whether it's recording now.
  useEffect(() => {
    let live = true;
    store.getMeeting(meetingId).then((r) => {
      if (!live || !r) return;
      setTitle(r.meeting.title);
      setNotes(r.raw_notes);
    });
    store.getTranscript(meetingId).then((segs: TranscriptSegment[]) => {
      if (live) setLines(segs.map((s) => ({ channel: s.channel, text: s.text, start_ms: s.start_ms })));
    });
    recording.status().then((s) => {
      if (live && s?.meeting_id === meetingId) setState(s.paused ? "paused" : "recording");
    });
    return () => {
      live = false;
    };
  }, [meetingId]);

  // Live events for this note.
  useEffect(() => {
    const unlisten = onLive((e) => {
      switch (e.type) {
        case "transcript":
          if (e.meeting_id !== meetingId) return;
          if (e.is_final) {
            setInterim((i) => ({ ...i, [e.channel]: undefined }));
            if (e.text.trim()) setLines((l) => [...l, { channel: e.channel, text: e.text, start_ms: e.start_ms }]);
          } else {
            setInterim((i) => ({ ...i, [e.channel]: e.text }));
          }
          break;
        case "level":
          setLevels((l) => ({ ...l, [e.channel]: e.level }));
          break;
        case "state":
          if (e.meeting_id !== meetingId) return;
          setState(e.state);
          if (e.state === "stopped") {
            setLevels({ mic: 0, system: 0 });
            setInterim({});
            setCanDiscard(false);
          }
          break;
        case "warning":
          setWarning(e.message);
          break;
        case "error":
          setError(e.message);
          break;
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [meetingId]);

  useEffect(() => {
    if (!canDiscard) return;
    const t = setTimeout(() => setCanDiscard(false), DISCARD_WINDOW_MS);
    return () => clearTimeout(t);
  }, [canDiscard]);

  const run = useCallback(async (f: () => Promise<void>) => {
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(String(e));
    }
  }, []);

  const start = () =>
    run(async () => {
      await recording.start(meetingId);
      setState("recording");
      setShowTranscript(true);
      setCanDiscard(true);
    });

  const live = state !== "stopped";
  const hearing = state === "recording" && Math.max(levels.mic, levels.system) > 0.15;

  if (discarded) {
    return (
      <div className="page">
        <div className="empty">
          <strong>Note discarded</strong>
          It's in the trash if you need it back.
        </div>
      </div>
    );
  }

  return (
    <div className="page">
      <input
        className="display note__title"
        value={title}
        placeholder="New note"
        aria-label="Note title"
        onChange={(e) => setTitle(e.target.value)}
        onBlur={() => title.trim() && store.renameMeeting(meetingId, title.trim())}
      />
      <div className="note__meta">
        <span className="chip">Today</span>
        <span className="chip">Me</span>
      </div>
      {notes !== null && (
        <Notepad initial={notes} onSave={(text) => store.setRawNotes(meetingId, text)} />
      )}

      {(warning || error) && (
        <div className="note__alert" role="alert">
          {error ?? warning}
        </div>
      )}

      {showTranscript && (
        <TranscriptPanel lines={lines} interim={interim} live={live} onClose={() => setShowTranscript(false)} />
      )}

      <div className="bottombar">
        {live ? (
          <div className="livepill livepill--live" role="group" aria-label="Recording controls">
            <button
              className="livepill__main"
              onClick={() => setShowTranscript((v) => !v)}
              aria-label={showTranscript ? "Hide transcript" : "Show transcript"}
            >
              <Bars levels={levels} hearing={hearing} paused={state === "paused"} />
              {state === "paused" ? "Paused" : "Transcribing"}
            </button>
            <button
              className="livepill__icon"
              onClick={() => run(() => recording.pause(state !== "paused"))}
              aria-label={state === "paused" ? "Resume" : "Pause"}
              title={state === "paused" ? "Resume" : "Pause"}
            >
              {state === "paused" ? "▶" : "❚❚"}
            </button>
            <button className="livepill__icon" onClick={() => run(recording.stop)} aria-label="Stop" title="Stop">
              ■
            </button>
          </div>
        ) : (
          <button className="livepill" onClick={start} aria-label="Start transcribing">
            <Bars levels={levels} hearing={false} paused />
            {lines.length ? "Resume" : "Start"}
          </button>
        )}
        {lines.length > 0 && !live && (
          <button className="btn btn--soft" onClick={() => setShowTranscript((v) => !v)}>
            {showTranscript ? "Hide transcript" : "Transcript"}
          </button>
        )}
        <div className="askbar">Ask anything</div>
      </div>
      {canDiscard && live && (
        <p className="note__discard">
          Started by mistake?{" "}
          <button
            className="linkbtn"
            onClick={() =>
              run(async () => {
                await recording.discard();
                setDiscarded(true);
              })
            }
          >
            Discard
          </button>
        </p>
      )}
    </div>
  );
}

function Bars({ levels, hearing, paused }: { levels: Record<Channel, number>; hearing: boolean; paused: boolean }) {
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

function Notepad({ initial, onSave }: { initial: string; onSave: (text: string) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (ref.current) {
      ref.current.innerText = initial;
      ref.current.focus();
    }
  }, [initial]);
  const save = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => ref.current && onSave(ref.current.innerText), 500);
  };
  return (
    <div
      ref={ref}
      className="notepad"
      contentEditable
      data-placeholder="Write notes…"
      aria-label="My notes"
      suppressContentEditableWarning
      onInput={save}
      onBlur={() => ref.current && onSave(ref.current.innerText)}
    />
  );
}

function TranscriptPanel({
  lines,
  interim,
  live,
  onClose,
}: {
  lines: Line[];
  interim: Partial<Record<Channel, string>>;
  live: boolean;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  // Follow new lines unless the user scrolled up to read.
  useEffect(() => {
    if (follow && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [lines, interim, follow]);
  const pending = (["system", "mic"] as Channel[]).filter((c) => interim[c]);
  return (
    <section className="transcript" aria-label="Transcript">
      <header className="transcript__head">
        <strong>Transcript</strong>
        <button className="linkbtn" onClick={onClose} aria-label="Close transcript">
          ✕
        </button>
      </header>
      <div
        ref={ref}
        className="transcript__body"
        onScroll={(e) => {
          const el = e.currentTarget;
          setFollow(el.scrollHeight - el.scrollTop - el.clientHeight < 24);
        }}
      >
        {lines.length === 0 && pending.length === 0 && (
          <p className="muted">{live ? "Listening…" : "No transcript yet."}</p>
        )}
        {lines.map((l, i) => (
          <p key={i} className="tline" data-channel={l.channel}>
            <span className="tline__who">{l.channel === "mic" ? "Me" : "Them"}</span>
            {l.text}
          </p>
        ))}
        {pending.map((c) => (
          <p key={`interim-${c}`} className="tline tline--interim" data-channel={c}>
            <span className="tline__who">{c === "mic" ? "Me" : "Them"}</span>
            {interim[c]}
          </p>
        ))}
      </div>
    </section>
  );
}

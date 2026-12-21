import { useCallback, useEffect, useRef, useState } from "react";
import { store, type Channel, type NoteBlock, type SourceRef, type TranscriptSegment } from "../lib/store";
import { onLive, recording, type RecordingState } from "../lib/recording";
import { notes as notesApi, onEnhance, stripTags } from "../lib/notes";
import { MeetingChat } from "../components/MeetingChat";
import { ConsentNotice } from "../components/ConsentNotice";
import { NoteAudio } from "../components/NoteAudio";
import { pieces, plain, type ChatMessage } from "../lib/chat";
import { GENERAL, templates as templatesApi, type Template } from "../lib/templates";

interface Line {
  channel: Channel;
  text: string;
  start_ms: number;
  end_ms: number;
}

/** A transcript span to highlight (a note's source). */
type Span = { start_ms: number; end_ms: number };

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
  const [enhanced, setEnhanced] = useState<NoteBlock[] | null>(null);
  const [edited, setEdited] = useState(false);
  const editedRef = useRef(false);
  editedRef.current = edited;
  const [writing, setWriting] = useState<string | null>(null);
  const [view, setView] = useState<"enhanced" | "mine">("mine");
  const [confirmRegenerate, setConfirmRegenerate] = useState(false);
  const [highlight, setHighlight] = useState<Span | null>(null);
  const [templateList, setTemplateList] = useState<Template[]>([]);
  const [templateId, setTemplateId] = useState<string>(GENERAL);
  // Bumped to remount the notepad after text is added from outside it (it
  // owns its content once mounted, and would save over the addition).
  const [padKey, setPadKey] = useState(0);
  const notesRef = useRef<string | null>(null);
  notesRef.current = notes;

  // Load the note, its saved transcript, and whether it's recording now.
  useEffect(() => {
    let live = true;
    store.getMeeting(meetingId).then((r) => {
      if (!live || !r) return;
      setTitle(r.meeting.title);
      setNotes(r.raw_notes);
      setEnhanced(r.enhanced_notes);
      setTemplateId(r.meeting.template_id ?? GENERAL);
      setEdited(r.enhanced_edited);
      if (r.enhanced_notes?.length) setView("enhanced");
    });
    store.getTranscript(meetingId).then((segs: TranscriptSegment[]) => {
      if (live)
        setLines(segs.map((s) => ({ channel: s.channel, text: s.text, start_ms: s.start_ms, end_ms: s.end_ms })));
    });
    templatesApi.list().then((t) => live && setTemplateList(t), () => {});
    recording.status().then((s) => {
      if (live && s?.meeting_id === meetingId) {
        setState(s.paused ? "paused" : "recording");
        setShowTranscript(true);
      }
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
            if (e.text.trim())
              setLines((l) => [...l, { channel: e.channel, text: e.text, start_ms: e.start_ms, end_ms: e.end_ms }]);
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
            // Stop doesn't regenerate edited notes (see stop_and_enhance); offer it.
            if (editedRef.current) {
              setView("enhanced");
              setConfirmRegenerate(true);
            }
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

  // Enhanced notes being written for this note (after Stop, or Regenerate).
  useEffect(() => {
    const unlisten = onEnhance((e) => {
      if (e.meeting_id !== meetingId) return;
      switch (e.type) {
        case "started":
          setWriting("");
          setView("enhanced");
          setError(null);
          break;
        case "delta":
          setWriting((w) => (w ?? "") + e.text);
          break;
        case "done":
          setWriting(null);
          setEnhanced(e.blocks);
          setEdited(false);
          setView("enhanced");
          break;
        case "error":
          setWriting(null);
          setError(`Couldn't write notes: ${e.message}`);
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

  const generate = () =>
    run(async () => {
      setConfirmRegenerate(false);
      await notesApi.enhance(meetingId);
    });

  // Switching template rewrites existing notes in the new shape.
  const chooseTemplate = (id: string) =>
    run(async () => {
      await templatesApi.setForNote(meetingId, id === GENERAL ? null : id);
      setTemplateId(id);
      if (enhanced && state === "stopped" && writing === null) {
        if (edited) {
          setView("enhanced");
          setConfirmRegenerate(true);
        } else {
          await notesApi.enhance(meetingId);
        }
      }
    });

  // A chat answer goes into the enhanced notes (with its sources) if there
  // are any, otherwise at the end of my notes.
  const addToNotes = (m: ChatMessage) => {
    if (enhanced?.length) {
      const blocks: NoteBlock[] = m.content
        .split("\n")
        .filter((l) => l.trim())
        .map((l) => ({
          text: plain(l),
          ai_generated: true,
          sources: pieces(l)
            .flatMap((p) => ("cite" in p ? p.cite : []))
            .map((n) => m.cites[n])
            .filter((s): s is [number, number] => !!s)
            .map(([start_ms, end_ms]) => ({ kind: "transcript" as const, start_ms, end_ms })),
        }));
      const next = [...enhanced, ...blocks];
      setEnhanced(next);
      setEdited(true);
      setView("enhanced");
      notesApi.saveEnhanced(meetingId, next).catch((e) => setError(String(e)));
    } else {
      const current = notesRef.current ?? "";
      const next = (current.trim() ? `${current.trimEnd()}\n\n` : "") + plain(m.content);
      setNotes(next);
      notesRef.current = next;
      store.setRawNotes(meetingId, next);
      setView("mine");
      setPadKey((k) => k + 1);
    }
  };

  const editBlock = (i: number, text: string) => {
    if (!enhanced || enhanced[i].text === text) return;
    const next = enhanced.map((b, j) => (j === i ? { ...b, text } : b));
    setEnhanced(next);
    setEdited(true);
    notesApi.saveEnhanced(meetingId, next).catch((e) => setError(String(e)));
  };

  const openSource = (src: SourceRef) => {
    if (src.kind === "transcript") {
      setHighlight({ start_ms: src.start_ms, end_ms: src.end_ms });
      setShowTranscript(true);
    } else {
      setView("mine");
    }
  };

  const live = state !== "stopped";
  const canGenerate = !live && writing === null && (lines.length > 0 || Boolean(notes?.trim()));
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
        {templateList.length > 0 && (
          <select
            className="chip chip--select"
            aria-label="Template"
            value={templateId}
            onChange={(e) => chooseTemplate(e.target.value)}
          >
            {templateList.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name}
              </option>
            ))}
          </select>
        )}
        {(enhanced || writing !== null) && (
          <div className="segmented" role="tablist" aria-label="Notes view">
            <button role="tab" aria-selected={view === "mine"} onClick={() => setView("mine")}>
              My notes
            </button>
            <button role="tab" aria-selected={view === "enhanced"} onClick={() => setView("enhanced")}>
              Enhanced
            </button>
          </div>
        )}
      </div>
      <NoteAudio meetingId={meetingId} />
      {view === "enhanced" && (enhanced || writing !== null) ? (
        <div className="enhanced" aria-label="Enhanced notes" aria-busy={writing !== null}>
          {writing !== null ? (
            <Streaming text={writing} />
          ) : (
            enhanced!.map((b, i) => <Block key={i} block={b} onEdit={(t) => editBlock(i, t)} onSource={openSource} />)
          )}
          {writing === null && canGenerate && (
            <div className="enhanced__actions">
              {confirmRegenerate ? (
                <span role="alert">
                  This replaces your edits to these notes.{" "}
                  <button className="linkbtn" onClick={generate}>
                    Regenerate anyway
                  </button>{" "}
                  ·{" "}
                  <button className="linkbtn" onClick={() => setConfirmRegenerate(false)}>
                    Cancel
                  </button>
                </span>
              ) : (
                <button className="btn btn--soft" onClick={() => (edited ? setConfirmRegenerate(true) : generate())}>
                  Regenerate
                </button>
              )}
            </div>
          )}
        </div>
      ) : (
        notes !== null && (
          <Notepad
            key={padKey}
            initial={notes}
            templates={templateList}
            onPickTemplate={chooseTemplate}
            onSave={(text) => {
              notesRef.current = text;
              setNotes(text);
              store.setRawNotes(meetingId, text);
            }}
          />
        )
      )}
      {!enhanced && writing === null && canGenerate && (
        <button className="btn btn--soft note__generate" onClick={generate}>
          Generate notes
        </button>
      )}

      <ConsentNotice meetingId={meetingId} />

      {(warning || error) && (
        <div className="note__alert" role="alert">
          {error ?? warning}
        </div>
      )}

      {showTranscript && (
        <TranscriptPanel
          lines={lines}
          interim={interim}
          live={live}
          highlight={highlight}
          onClose={() => {
            setShowTranscript(false);
            setHighlight(null);
          }}
        />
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
        <MeetingChat
          meetingId={meetingId}
          live={live}
          onOpen={() => setShowTranscript(false)}
          onAddToNotes={writing === null ? addToNotes : undefined}
          hasContent={live || lines.length > 0 || Boolean(notes?.trim())}
          onCite={(span) => {
            setHighlight(span);
            setShowTranscript(true);
          }}
        />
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

function Notepad({
  initial,
  onSave,
  templates,
  onPickTemplate,
}: {
  initial: string;
  onSave: (text: string) => void;
  templates: Template[];
  onPickTemplate: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  // "/" picker: the text typed after the slash, and the highlighted option.
  const [slash, setSlash] = useState<string | null>(null);
  const [active, setActive] = useState(0);
  const [menuAt, setMenuAt] = useState<{ top: number; left: number }>({ top: 0, left: 0 });
  // Set once on mount; later saves don't reset the cursor.
  useEffect(() => {
    if (ref.current) {
      ref.current.innerText = initial;
      ref.current.focus();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const save = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => ref.current && onSave(ref.current.innerText), 500);
  };
  const beforeCaret = (): { node: Text; offset: number; text: string } | null => {
    const sel = window.getSelection();
    const node = sel?.anchorNode;
    if (!sel || !node || node.nodeType !== Node.TEXT_NODE || !ref.current?.contains(node)) return null;
    return { node: node as Text, offset: sel.anchorOffset, text: (node.textContent ?? "").slice(0, sel.anchorOffset) };
  };
  const updateSlash = () => {
    const at = beforeCaret();
    const m = at && /(?:^|\s)\/([\w-]*)$/.exec(at.text);
    setSlash(m ? m[1] : null);
    setActive(0);
    // Open the menu just under the caret.
    const sel = window.getSelection();
    const wrap = ref.current?.parentElement;
    if (m && sel?.rangeCount && wrap) {
      const r = sel.getRangeAt(0).getBoundingClientRect();
      const w = wrap.getBoundingClientRect();
      setMenuAt({ top: r.bottom - w.top + 4, left: Math.max(0, r.left - w.left - 8) });
    }
  };
  const matches = slash === null ? [] : templates.filter((t) => t.name.toLowerCase().includes(slash.toLowerCase()));
  const pick = (t: Template) => {
    const at = beforeCaret();
    if (at && slash !== null) {
      // Remove the "/query" that opened the picker.
      const full = at.node.textContent ?? "";
      const start = at.offset - slash.length - 1;
      at.node.textContent = full.slice(0, start) + full.slice(at.offset);
      const range = document.createRange();
      range.setStart(at.node, start);
      range.collapse(true);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(range);
    }
    setSlash(null);
    save();
    onPickTemplate(t.id);
  };
  return (
    <div className="notepad-wrap">
      <div
        ref={ref}
        className="notepad"
        contentEditable
        data-placeholder="Write notes… (type / to pick a template)"
        role="textbox"
        aria-multiline="true"
        aria-label="My notes"
        suppressContentEditableWarning
        onInput={() => {
          save();
          updateSlash();
        }}
        onKeyDown={(e) => {
          if (slash === null || matches.length === 0) return;
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setActive((a) => (a + (e.key === "ArrowDown" ? 1 : matches.length - 1)) % matches.length);
          } else if (e.key === "Enter" || e.key === "Tab") {
            e.preventDefault();
            pick(matches[Math.min(active, matches.length - 1)]);
          } else if (e.key === "Escape") {
            e.preventDefault();
            setSlash(null);
          }
        }}
        onBlur={() => {
          setSlash(null);
          if (ref.current) onSave(ref.current.innerText);
        }}
      />
      {slash !== null && matches.length > 0 && (
        <ul className="slashmenu" role="listbox" aria-label="Templates" style={menuAt}>
          {matches.map((t, i) => (
            <li
              key={t.id}
              role="option"
              aria-selected={i === active}
              onMouseDown={(e) => {
                e.preventDefault();
                pick(t);
              }}
            >
              {t.name}
              {!t.built_in && <span className="muted"> · custom</span>}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TranscriptPanel({
  lines,
  interim,
  live,
  highlight,
  onClose,
}: {
  lines: Line[];
  interim: Partial<Record<Channel, string>>;
  live: boolean;
  highlight: Span | null;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState(true);
  const inSpan = (l: Line) => !!highlight && l.start_ms < highlight.end_ms && highlight.start_ms < l.end_ms;
  // Jump to a note's source.
  useEffect(() => {
    if (!highlight) return;
    setFollow(false);
    ref.current?.querySelector(".tline--source")?.scrollIntoView({ block: "center" });
  }, [highlight]);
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
          <p key={i} className={inSpan(l) ? "tline tline--source" : "tline"} data-channel={l.channel}>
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

/** Notes as they stream in, with source tags hidden. */
function Streaming({ text }: { text: string }) {
  const shown = stripTags(text);
  return (
    <div className="enhanced__streaming">
      {shown ? shown.split("\n").filter((l) => l.trim()).map((l, i) => <Markdownish key={i} text={l} ai />) : (
        <p className="muted">Writing notes…</p>
      )}
    </div>
  );
}

function kindOf(text: string): { kind: "h" | "li" | "p"; body: string; indent: number } {
  const indent = Math.min(3, Math.floor((text.length - text.trimStart().length) / 2));
  const t = text.trim();
  if (/^#{1,6}\s/.test(t)) return { kind: "h", body: t.replace(/^#{1,6}\s+/, ""), indent: 0 };
  if (/^[-*•]\s/.test(t)) return { kind: "li", body: t.replace(/^[-*•]\s+/, ""), indent };
  return { kind: "p", body: t, indent: 0 };
}

function Markdownish({ text, ai }: { text: string; ai: boolean }) {
  const { kind, body, indent } = kindOf(text);
  const cls = `nb nb--${kind}${ai ? " nb--ai" : ""}`;
  return (
    <div className={cls} style={indent ? { marginLeft: indent * 18 } : undefined}>
      {body.replace(/\*\*/g, "")}
    </div>
  );
}

/** One enhanced line: editable, grey if AI-written, with its sources. */
function Block({
  block,
  onEdit,
  onSource,
}: {
  block: NoteBlock;
  onEdit: (text: string) => void;
  onSource: (s: SourceRef) => void;
}) {
  const { kind, body, indent } = kindOf(block.text);
  const prefix = block.text.slice(0, block.text.length - block.text.trimStart().length) +
    (kind === "h" ? block.text.trim().match(/^#{1,6}\s+/)![0] : kind === "li" ? block.text.trim().match(/^[-*•]\s+/)![0] : "");
  return (
    <div
      className={`nb nb--${kind}${block.ai_generated ? " nb--ai" : ""}`}
      style={indent ? { marginLeft: indent * 18 } : undefined}
      data-ai={block.ai_generated}
    >
      <span
        className="nb__text"
        contentEditable
        suppressContentEditableWarning
        onBlur={(e) => onEdit(prefix + (e.currentTarget.textContent ?? "").trim())}
      >
        {body}
      </span>
      {block.sources.length > 0 && (
        <button
          className="nb__source"
          title={block.sources.map(sourceLabel).join(", ")}
          aria-label={`Source: ${sourceLabel(block.sources[0])}`}
          onClick={() => onSource(block.sources[0])}
        >
          {block.sources[0].kind === "transcript" ? "↗" : "✎"}
        </button>
      )}
    </div>
  );
}

function sourceLabel(s: SourceRef): string {
  if (s.kind === "raw_note") return `my note, line ${s.line + 1}`;
  const m = Math.floor(s.start_ms / 60_000);
  const sec = Math.floor((s.start_ms % 60_000) / 1000);
  return `transcript at ${m}:${String(sec).padStart(2, "0")}`;
}

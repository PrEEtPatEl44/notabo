import { useCallback, useEffect, useRef, useState } from "react";
import { store, type Channel, type NoteBlock, type SourceRef, type TranscriptSegment } from "../lib/store";
import { onLive, recording, trimLine, type RecordingState } from "../lib/recording";
import { notes as notesApi, onEnhance, stripTags } from "../lib/notes";
import { MeetingChat } from "../components/MeetingChat";
import { ConsentNotice } from "../components/ConsentNotice";
import { Bars } from "../components/Bars";
import { NoteAudio } from "../components/NoteAudio";
import { Agenda, EventDetails, People, Planned, useDetails } from "../components/MeetingDetails";
import { ConfirmTrash } from "../components/ConfirmTrash";
import { Panel } from "../components/Panel";
import { stamp, Transcript, type Line, type Span } from "../components/Transcript";
import {
  CalendarIcon,
  ChevronIcon,
  ClockIcon,
  CopyIcon,
  CrumbIcon,
  MoreIcon,
  NotesIcon,
  RedoIcon,
  StopIcon,
} from "../components/icons";
import { pieces, plain, type ChatMessage } from "../lib/chat";
import { onNoteLinked } from "../lib/calendar";
import { useSpeakers, who, type Speaker } from "../lib/speakers";
import { clockTime, dayLabel } from "../lib/meetings";
import { useMenu } from "../lib/useMenu";
import { GENERAL, templates as templatesApi, type Template } from "../lib/templates";

type View = "enhanced" | "mine" | "transcript";

export function NotePage({
  meetingId,
  startNow = false,
  at = null,
  onHome,
  onOpenNote,
}: {
  meetingId: string;
  startNow?: boolean;
  /** Opens on this moment of the transcript. */
  at?: [number, number] | null;
  onHome: () => void;
  onOpenNote: (id: string) => void;
}) {
  const details = useDetails(meetingId);
  const [title, setTitle] = useState("");
  const typedTitle = useRef(false);
  const [notes, setNotes] = useState<string | null>(null);
  const [lines, setLines] = useState<Line[]>([]);
  const speakers = useSpeakers(meetingId, lines);
  const [interim, setInterim] = useState<Partial<Record<Channel, string>>>({});
  const [state, setState] = useState<RecordingState>("stopped");
  const [levels, setLevels] = useState<Record<Channel, number>>({ mic: 0, system: 0 });
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [startedAt, setStartedAt] = useState<string | null>(null);
  const [discarded, setDiscarded] = useState(false);
  const [confirmTrash, setConfirmTrash] = useState(false);
  const [enhanced, setEnhanced] = useState<NoteBlock[] | null>(null);
  const [edited, setEdited] = useState(false);
  const editedRef = useRef(false);
  editedRef.current = edited;
  const [writing, setWriting] = useState<string | null>(null);
  const writingRef = useRef<string | null>(null);
  writingRef.current = writing;
  const [view, setView] = useState<View>(at ? "transcript" : "mine");
  // A tab picked while the note loads isn't taken back by the loading.
  const pickedRef = useRef(!!at);
  const [confirmRegenerate, setConfirmRegenerate] = useState(false);
  const [highlight, setHighlight] = useState<Span | null>(at ? { start_ms: at[0], end_ms: at[1] } : null);
  const [templateList, setTemplateList] = useState<Template[]>([]);
  const [templateId, setTemplateId] = useState<string>(GENERAL);
  // Bumped to remount the notepad after text is added from outside it (it
  // owns its content once mounted, and would save over the addition).
  const [padKey, setPadKey] = useState(0);
  // My notes as they are on screen. Typing is saved a moment later, or at once
  // when the note closes.
  const notesRef = useRef<string | null>(null);
  const unsaved = useRef<ReturnType<typeof setTimeout> | null>(null);
  const saveNotes = useCallback(() => {
    if (unsaved.current) clearTimeout(unsaved.current);
    unsaved.current = null;
    if (notesRef.current === null) return;
    setNotes(notesRef.current);
    void store.setRawNotes(meetingId, notesRef.current);
  }, [meetingId]);
  useEffect(
    () => () => {
      if (unsaved.current) saveNotes();
    },
    [saveNotes],
  );

  // Load the note, its saved transcript, and whether it's recording now.
  useEffect(() => {
    let live = true;
    store.getMeeting(meetingId).then((r) => {
      if (!live || !r) return;
      setTitle(r.meeting.title);
      setStartedAt(r.meeting.started_at);
      setNotes(r.raw_notes);
      notesRef.current = r.raw_notes;
      setEnhanced(r.enhanced_notes);
      setTemplateId(r.meeting.template_id ?? GENERAL);
      setEdited(r.enhanced_edited);
      if (r.enhanced_notes?.length && !pickedRef.current) setView("enhanced");
    });
    store.getTranscript(meetingId).then((segs: TranscriptSegment[]) => {
      if (live)
        setLines(segs);
    });
    templatesApi.list().then((t) => live && setTemplateList(t), () => {});
    recording.status().then((s) => {
      if (live && s?.meeting_id === meetingId) {
        setState(s.paused ? "paused" : "recording");
      }
    });
    return () => {
      live = false;
    };
  }, [meetingId]);

  // The calendar may have named the note and picked its template.
  useEffect(() => {
    const unlisten = onNoteLinked((id) => {
      if (id !== meetingId) return;
      void store.getMeeting(id).then((r) => {
        if (!r) return;
        // Not under someone typing a name.
        if (!typedTitle.current) setTitle(r.meeting.title);
        setStartedAt(r.meeting.started_at);
        setTemplateId(r.meeting.template_id ?? GENERAL);
      });
    });
    return () => {
      void unlisten.then((f) => f());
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
              setLines((l) => [...l, e]);
          } else {
            setInterim((i) => ({ ...i, [e.channel]: e.text }));
          }
          break;
        case "trimmed":
          if (e.meeting_id !== meetingId) return;
          setLines((l) => trimLine(l, e));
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
          // Opened partway through. Otherwise stay where the user went.
          if (writingRef.current === null && !pickedRef.current) setView("enhanced");
          setWriting((w) => (w ?? "") + e.text);
          break;
        case "done":
          setWriting(null);
          setEnhanced(e.blocks);
          setEdited(false);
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
    });
  // A new note starts by itself, once.
  const started = useRef(false);
  useEffect(() => {
    if (!startNow || started.current) return;
    started.current = true;
    void start();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [startNow]);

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
      notesRef.current = next;
      saveNotes();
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

  const showSpan = (span: Span) => {
    setHighlight(span);
    setView("transcript");
  };
  const askToRegenerate = () => {
    setView("enhanced");
    setConfirmRegenerate(true);
  };

  const openSource = (src: SourceRef) => {
    if (src.kind === "transcript") {
      showSpan({ start_ms: src.start_ms, end_ms: src.end_ms });
    } else {
      setView("mine");
    }
  };

  const live = state !== "stopped";
  const canGenerate = !live && writing === null && (lines.length > 0 || Boolean(notes?.trim()));
  const hasEnhanced = !!enhanced || writing !== null;

  const discard = () =>
    run(async () => {
      await (live ? recording.discard() : store.trashMeeting(meetingId));
      setDiscarded(true);
    });

  const crumb = (
    <>
      <button className="crumb" onClick={onHome} aria-label="Back to Home">
        Home
      </button>
      <CrumbIcon />
    </>
  );
  if (discarded) {
    return (
      <Panel crumb={crumb} title={<span className="head__title">{title || "New note"}</span>}>
        <div className="empty">
          <strong>Moved to trash</strong>
          You can restore it in Settings.
        </div>
      </Panel>
    );
  }

  const tab = (v: View, name: string) => (
    <button
      className="tab"
      aria-pressed={view === v || (v === "mine" && view === "enhanced" && !hasEnhanced)}
      onClick={() => {
        pickedRef.current = true;
        setView(v);
        setHighlight(null);
      }}
    >
      {name}
    </button>
  );

  return (
    <Panel
      crumb={crumb}
      title={<span className="head__title">{title || "New note"}</span>}
      actions={
        <>
          <MoreMenu onDiscard={() => setConfirmTrash(true)} />
          {confirmTrash && (
            <ConfirmTrash
              title={title}
              live={live}
              onCancel={() => setConfirmTrash(false)}
              onConfirm={() => {
                setConfirmTrash(false);
                void discard();
              }}
            />
          )}
        </>
      }
      tabs={
        <>
          {hasEnhanced && tab("enhanced", "AI notes")}
          {tab("mine", "My notes")}
          {tab("transcript", "Transcript")}
          <span className="spacer" />
          {view === "transcript" && lines.length > 0 && <CopyButton lines={lines} speakers={speakers} />}
          {state === "recording" ? (
            <span className="livepill" role="group" aria-label="Transcribing">
              <Bars levels={levels} paused={false} />
              Recording
              <button className="livepill__stop" onClick={() => run(recording.stop)} aria-label="Stop" title="Stop">
                <StopIcon />
              </button>
            </span>
          ) : (
            <button className="btn" onClick={() => (state === "paused" ? run(() => recording.pause(false)) : start())}>
              {live || lines.length ? "Resume" : "Start"}
            </button>
          )}
        </>
      }
      footer={
        <div className="bottombar">
          <MeetingChat
            meetingId={meetingId}
            live={live}
            onAddToNotes={writing === null ? addToNotes : undefined}
            hasContent={live || lines.length > 0 || Boolean(notes?.trim())}
            onCite={showSpan}
          />
        </div>
      }
    >
      <div className="doc">
        <div className="doc__main">
          <input
            className="note__title"
            value={title}
            placeholder="New note"
            aria-label="Note title"
            onChange={(e) => {
              typedTitle.current = true;
              setTitle(e.target.value);
            }}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            onBlur={() => {
              // Only a name that was typed is mine; it's never replaced.
              if (typedTitle.current && title.trim()) void store.renameMeeting(meetingId, title.trim());
              typedTitle.current = false;
            }}
          />

          <ConsentNotice meetingId={meetingId} />
          {(warning || error) && (
            <div className="alert" role="alert">
              {error ?? warning}
            </div>
          )}
          {confirmRegenerate && canGenerate && view === "enhanced" && (
            <div className="alert alert--row" role="alert">
              <span>This replaces your edits to these notes.</span>
              <button className="btn" onClick={() => setConfirmRegenerate(false)}>
                Cancel
              </button>
              <button className="btn btn--primary" onClick={generate}>
                Regenerate anyway
              </button>
            </div>
          )}

          {view === "transcript" ? (
            <>
              {!live && <NoteAudio meetingId={meetingId} />}
              <TranscriptView
                meetingId={meetingId}
                lines={lines}
                speakers={speakers}
                interim={interim}
                live={live}
                highlight={highlight}
              />
            </>
          ) : view === "enhanced" && hasEnhanced ? (
            <div className="enhanced" aria-label="Enhanced notes" aria-busy={writing !== null}>
              {writing !== null ? (
                <Streaming text={writing} />
              ) : (
                enhanced!.map((b, i) => <Block key={i} block={b} onEdit={(t) => editBlock(i, t)} onSource={openSource} />)
              )}
            </div>
          ) : (
            notes !== null && (
              <Notepad
                key={padKey}
                initial={notes}
                templates={templateList}
                onPickTemplate={chooseTemplate}
                onType={(text) => {
                  notesRef.current = text;
                  if (unsaved.current) clearTimeout(unsaved.current);
                  unsaved.current = setTimeout(saveNotes, 500);
                }}
                onLeave={saveNotes}
              />
            )
          )}
          {view !== "transcript" && !hasEnhanced && canGenerate && (
            <button className="btn note__generate" onClick={generate}>
              Generate notes
            </button>
          )}
        </div>

        <aside className="props" aria-label="Meeting details">
          <h2 className="props__label">Details</h2>
          {startedAt && (
            <span className="prop">
              <CalendarIcon />
              {dayLabel(new Date(startedAt))}, {clockTime(startedAt)}
            </span>
          )}
          {lines.length > 0 && (
            <span className="prop">
              <ClockIcon />
              {length(lines)}
            </span>
          )}
          {details?.event && (
            <Planned
              event={details.event}
              end={startedAt && !live && lines.length ? Date.parse(startedAt) + Math.max(...lines.map((l) => l.end_ms)) : null}
            />
          )}
          <TemplateMenu
            templates={templateList}
            templateId={templateId}
            onTemplate={chooseTemplate}
            onRegenerate={hasEnhanced && canGenerate ? () => (edited ? askToRegenerate() : void generate()) : undefined}
          />
          {details && <EventDetails id={meetingId} details={details} onOpenNote={onOpenNote} />}
          <People heard={people(lines, speakers)} speakers={speakers} event={details?.event ?? null} />
          <Agenda event={details?.event ?? null} />
        </aside>
      </div>
    </Panel>
  );
}

/** Everyone heard, me first. */
function people(lines: Line[], speakers: Speaker[]): string[] {
  const names = [...new Set(lines.map((l) => who(l, speakers)))];
  return names.sort((a, b) => Number(b === "Me") - Number(a === "Me"));
}

/** How long the recorded part is. */
function length(lines: Line[]): string {
  const mins = Math.round(Math.max(...lines.map((l) => l.end_ms)) / 60_000);
  if (mins < 1) return "Under a minute";
  return mins < 60 ? `${mins} min` : `${Math.floor(mins / 60)} h ${mins % 60} min`;
}

/** How the notes are written: the template, and writing them again. */
function TemplateMenu({
  templates,
  templateId,
  onTemplate,
  onRegenerate,
}: {
  templates: Template[];
  templateId: string;
  onTemplate: (id: string) => void;
  onRegenerate?: () => void;
}) {
  const { open, setOpen, ref } = useMenu();
  if (templates.length === 0) return null;
  const name = templates.find((t) => t.id === templateId)?.name ?? "General";
  const pick = (f: () => void) => () => {
    setOpen(false);
    f();
  };
  return (
    <div className="props__menu" ref={ref}>
      <button
        className="prop prop--btn"
        aria-label={`Template: ${name}`}
        aria-haspopup="menu"
        aria-expanded={open}
        title="How the notes are written"
        onClick={() => setOpen(!open)}
      >
        <NotesIcon />
        {name}
        <ChevronIcon />
      </button>
      {open && (
        <div className="menu" role="menu" aria-label="Template">
          {templates.map((t) => (
            <button key={t.id} role="menuitemradio" aria-checked={t.id === templateId} onClick={pick(() => onTemplate(t.id))}>
              {t.name}
            </button>
          ))}
          {onRegenerate && (
            <div className="menu__group">
              <button role="menuitem" onClick={pick(onRegenerate)}>
                <RedoIcon />
                Regenerate notes
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function MoreMenu({ onDiscard }: { onDiscard: () => void }) {
  const { open, setOpen, ref } = useMenu();
  return (
    <div className="more" ref={ref}>
      <button className="iconbtn" aria-label="More" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        <MoreIcon />
      </button>
      {open && (
        <div className="menu menu--right" role="menu" aria-label="More">
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              onDiscard();
            }}
          >
            Move to trash
          </button>
        </div>
      )}
    </div>
  );
}

function CopyButton({ lines, speakers }: { lines: Line[]; speakers: Speaker[] }) {
  const [copied, setCopied] = useState(false);
  const text = () => lines.map((l) => `${who(l, speakers)}: ${l.text}`).join("\n");
  return (
    <button
      className="btn"
      aria-label={copied ? "Copied" : "Copy transcript"}
      title="Copy transcript"
      onClick={() =>
        navigator.clipboard.writeText(text()).then(
          () => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          },
          () => {},
        )
      }
    >
      <CopyIcon />
      {copied ? "Copied" : "Copy"}
    </button>
  );
}

function Notepad({
  initial,
  onType,
  onLeave,
  templates,
  onPickTemplate,
}: {
  initial: string;
  onType: (text: string) => void;
  onLeave: () => void;
  templates: Template[];
  onPickTemplate: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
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
  const save = () => ref.current && onType(ref.current.innerText);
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
        data-placeholder="Write notes, or type / for templates"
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
          onLeave();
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

/** The transcript in place of the notes. Follows new lines while the page is
 *  scrolled to the end. */
function TranscriptView({
  meetingId,
  lines,
  speakers,
  interim,
  live,
  highlight,
}: {
  meetingId: string;
  lines: Line[];
  speakers: Speaker[];
  interim: Partial<Record<Channel, string>>;
  live: boolean;
  highlight: Span | null;
}) {
  const ref = useRef<HTMLElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    const page = ref.current?.closest(".scroll");
    if (!page) return;
    const onScroll = () => (follow.current = page.scrollHeight - page.scrollTop - page.clientHeight < 40);
    page.addEventListener("scroll", onScroll);
    return () => page.removeEventListener("scroll", onScroll);
  }, []);
  useEffect(() => {
    const page = ref.current?.closest(".scroll");
    if (page && live && follow.current && !highlight) page.scrollTop = page.scrollHeight;
  }, [lines, interim, live, highlight]);
  useEffect(() => {
    if (highlight) ref.current?.querySelector(".tline--source")?.scrollIntoView({ block: "center" });
  }, [highlight, lines.length > 0]);
  const empty = lines.length === 0 && !interim.mic && !interim.system;
  return (
    <section ref={ref} className="transcript" aria-label="Transcript">
      {empty && <p className="muted">{live ? "Listening…" : "No transcript yet."}</p>}
      <Transcript lines={lines} speakers={speakers} interim={interim} highlight={highlight} meetingId={meetingId} />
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

/** A bullet. To-dos ("- [ ] ...") read as bullets too. */
const BULLET = /^[-*•]\s+(\[[ xX]\]\s+)?/;

function kindOf(text: string): { kind: "h" | "li" | "p"; body: string; indent: number } {
  const indent = Math.min(3, Math.floor((text.length - text.trimStart().length) / 2));
  const t = text.trim();
  if (/^#{1,6}\s/.test(t)) return { kind: "h", body: t.replace(/^#{1,6}\s+/, ""), indent: 0 };
  if (BULLET.test(t)) return { kind: "li", body: t.replace(BULLET, ""), indent };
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
  // What comes before the words, kept as it is when they're edited.
  const mark = { h: /^#{1,6}\s+/, li: BULLET, p: /^/ }[kind];
  const prefix =
    block.text.slice(0, block.text.length - block.text.trimStart().length) + block.text.trim().match(mark)![0];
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
          {block.sources[0].kind === "transcript" ? stamp(block.sources[0].start_ms) : <NotesIcon />}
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

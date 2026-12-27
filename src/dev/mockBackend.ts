// A fake Rust side for browser-only runs (Playwright, `pnpm dev:mock`).
// Loaded only when VITE_MOCK_BACKEND is set; production builds drop it.
// It mirrors the command names in src/lib/*.ts, which the Rust contract test
// checks against the real commands.
import type { OverlayView } from "../lib/overlay";
import type { Attendee, Platform } from "../lib/calendar";
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { LiveEvent } from "../lib/recording";
import type { Meeting, MeetingSummary, NoteBlock } from "../lib/store";
import type { EnhanceEvent } from "../lib/notes";
import type { ChatEvent, ChatMessage, Exchange, LibraryAnswer, Place, SavedChat } from "../lib/chat";
import type { Recipe } from "../lib/recipes";
import type { ConnectionReport, Settings } from "../lib/settings";

const demo = location.search.startsWith("?demo");

const meetings: (Meeting & {
  raw_notes: string;
  deleted_at: string | null;
  enhanced?: NoteBlock[] | null;
  enhanced_edited?: boolean;
})[] = [];
// Mirrors notabo_core::templates::built_in (names only matter here).
const BUILT_IN = [
  ["general", "General"], ["one-on-one", "1:1"], ["standup", "Standup"],
  ["customer-call", "Customer / sales call"], ["interview", "Interview"], ["kickoff", "Project kickoff"],
].map(([id, name]) => ({ id, name, instructions: `${name} structure`, built_in: true }));
let customTemplates: { id: string; name: string; instructions: string; built_in: boolean }[] = [];
const transcripts: Record<string, { channel: "mic" | "system"; text: string; start_ms: number; speaker?: string | null }[]> = {};
// Speaker names: `${meeting}/${label}` to a person's name.
const people = ["Dana", "Priya Shah"];
const named: Record<string, string> = {};
const labelsOf = (id: string) => [
  ...new Set((transcripts[id] ?? []).filter((t) => t.channel === "system").map((t) => t.speaker ?? "")),
];

const chats: Record<string, ChatMessage[]> = {};
const savedChats: (SavedChat & { exchanges: Exchange[] })[] = [];
const spansOf = (id: string): [number, number][] => (transcripts[id] ?? []).map((l) => [l.start_ms, l.start_ms + 300]);
// Mirrors notabo_core::recipes::built_in (commands and scopes matter here).
const BUILT_IN_RECIPES: Recipe[] = [
  ["follow-up-email", "Follow-up email", "single_meeting"],
  ["action-items", "Action items", "single_meeting"],
  ["decisions", "Decisions", "single_meeting"],
  ["coach", "Sales call coaching", "single_meeting"],
  ["weekly-recap", "Weekly recap", "multi_meeting"],
  ["objections", "Objections raised", "multi_meeting"],
].map(([cmd, name, scope]) => ({
  id: `builtin-${cmd}`,
  slash_command: cmd,
  name,
  prompt: `${name} prompt`,
  scope: scope as Recipe["scope"],
  built_in: true,
}));
let customRecipes: Recipe[] = [];

function ask(id: string, question: string, recipe: string | null = null): Promise<ChatMessage> {
  if (recipe && ![...BUILT_IN_RECIPES, ...customRecipes].some((r) => r.slash_command === recipe))
    return Promise.reject(`There's no /${recipe} recipe`);
  const label = recipe ? `/${recipe}${question ? ` ${question}` : ""}` : null;
  const fire = (e: ChatEvent) => void emit("chat", e);
  const now = () => new Date().toISOString();
  chats[id] ??= [];
  fire({ type: "started", meeting_id: id, spans: spansOf(id) });
  const n = (transcripts[id] ?? []).length;
  const answer = recipe === "action-items"
    ? `- [ ] Me: send the pricing sheet [T${n}]`
    : demo
    ? `Two things came up:\n- **Two screens are missing**, and Luis can't start without them [T2].\n- Search needs a test with real customer data. Maya will set it up this week, and the results decide the launch date [T${n}].\n\nNobody named a new date yet.`
    : n
    ? `They want to look at the renewal [T1] and you said pricing is your main question [T${n}].`
    : "Nothing has been said yet.";
  const parts = answer.match(/.{1,16}/gs) ?? [];
  return new Promise((resolve) => {
    parts.forEach((text, i) => setTimeout(() => fire({ type: "delta", meeting_id: id, text }), 30 * (i + 1)));
    setTimeout(() => {
      // Pinned at answer time, as the real command does.
      const spans = spansOf(id);
      const cites = Object.fromEntries([1, n].filter((k) => spans[k - 1]).map((k) => [String(k), spans[k - 1]]));
      const message: ChatMessage = { role: "assistant", content: answer, cites, created_at: now() };
      chats[id].push({ role: "user", content: recipe ? `${recipe} prompt` : question, label, cites: {}, created_at: now() }, message);
      fire({ type: "done", meeting_id: id, message });
      resolve(message);
    }, 30 * (parts.length + 2));
  });
}

// A scripted call: interim then final lines, levels, as the real recorder emits.
let live: { id: string; paused: boolean; timers: ReturnType<typeof setTimeout>[] } | null = null;
const SCRIPT: [number, "mic" | "system", string, boolean][] = [
  [300, "system", "Thanks for joining, let's", false],
  [600, "system", "Thanks for joining, let's look at the renewal.", true],
  [900, "mic", "Sounds good, pricing is", false],
  [1200, "mic", "Sounds good, pricing is my main question.", true],
];
const send = (e: LiveEvent) => void emit("recording", e);
// Tests send warnings, errors and lines themselves.
(window as any).__mockLive = (e: LiveEvent) => {
  if (e.type === "transcript" && e.is_final)
    (transcripts[e.meeting_id] ??= []).push({ channel: e.channel, text: e.text, start_ms: e.start_ms, speaker: e.speaker });
  send(e);
};
(window as any).__mockRecordingId = () => live?.id;
/** Names the latest note, as the calendar or AI would. */
(window as any).__mockName = (title: string) => {
  const m = meetings[meetings.length - 1];
  m.title = title;
  void emit("note-linked", m.id);
};
(window as any).__mockNotes = () => meetings.map((m) => m.raw_notes);
(window as any).__mockEnhanceEvent = (e: unknown) => void emit("enhance", e);
(window as any).__mockConsentEvent = (post: unknown) => void emit("consent", post);
function startScript(id: string) {
  live = { id, paused: false, timers: [] };
  send({ type: "state", meeting_id: id, state: "recording" });
  for (const [at, channel, text, is_final] of SCRIPT) {
    live.timers.push(
      setTimeout(() => {
        if (!live || live.paused) return;
        send({ type: "level", channel, level: 0.7 });
        // On-device transcription doesn't tell voices apart.
        const speaker = channel === "system" && !(window as any).__mockOneGuest ? "speaker_0" : null;
        if (is_final) (transcripts[id] ??= []).push({ channel, text, start_ms: at, speaker });
        send({ type: "transcript", meeting_id: id, channel, speaker, start_ms: at, end_ms: at + 300, text, is_final });
      }, at),
    );
  }
}
// Scripted enhanced notes, streamed like the real model (tags included).
const NOTES = "Renewal and pricing check-in.\n### Renewal\n- Reviewed the renewal [T1]\n- Pricing is the main open question [T2]\n";
function enhance(id: string): Promise<NoteBlock[]> {
  const m = meetings.find((x) => x.id === id);
  const fire = (e: EnhanceEvent) => void emit("enhance", e);
  if (!m) return Promise.reject("This note no longer exists");
  fire({ type: "started", meeting_id: id });
  const parts = NOTES.match(/.{1,18}/gs) ?? [];
  return new Promise((resolve) => {
    parts.forEach((text, i) => setTimeout(() => fire({ type: "delta", meeting_id: id, text }), 40 * (i + 1)));
    setTimeout(() => {
      const t = transcripts[id] ?? [];
      const blocks: NoteBlock[] = [
        {
          text: `Renewal and pricing check-in (${[...BUILT_IN, ...customTemplates].find((x) => x.id === (m.template_id ?? "general"))?.name ?? "General"}).`,
          ai_generated: true,
          sources: [],
        },
        { text: "### Renewal", ai_generated: true, sources: [] },
        ...t.map((line, i) => ({
          text: i === 0 ? "- Reviewed the renewal" : "- Pricing is the main open question",
          ai_generated: true,
          sources: [{ kind: "transcript" as const, start_ms: line.start_ms, end_ms: line.start_ms + 300 }],
        })),
        ...m.raw_notes
          .split("\n")
          .filter((l) => l.trim())
          .map((l, line) => ({ text: `- ${l.trim()}`, ai_generated: false, sources: [{ kind: "raw_note" as const, line }] })),
      ];
      m.enhanced = blocks;
      m.enhanced_edited = false;
      fire({ type: "done", meeting_id: id, blocks });
      resolve(blocks);
    }, 40 * (parts.length + 2));
  });
}

// Saved audio per note (Settings › Save meeting audio), as data: URLs.
const savedAudio: Record<string, { path: string; offset_ms: number }[]> = {};

/** One second of 16 kHz mono silence as a WAV data: URL. */
function silentWav(): string {
  const n = 16000;
  const buf = new DataView(new ArrayBuffer(44 + n * 2));
  const str = (o: number, s: string) => [...s].forEach((c, i) => buf.setUint8(o + i, c.charCodeAt(0)));
  str(0, "RIFF"); buf.setUint32(4, 36 + n * 2, true); str(8, "WAVE"); str(12, "fmt ");
  buf.setUint32(16, 16, true); buf.setUint16(20, 1, true); buf.setUint16(22, 1, true);
  buf.setUint32(24, 16000, true); buf.setUint32(28, 32000, true); buf.setUint16(32, 2, true);
  buf.setUint16(34, 16, true); str(36, "data"); buf.setUint32(40, n * 2, true);
  let bin = "";
  new Uint8Array(buf.buffer).forEach((b) => (bin += String.fromCharCode(b)));
  return "data:audio/wav;base64," + btoa(bin);
}

function saveAudio(id: string | null) {
  if (!id || !settings.transcription.keep_recordings) return;
  (savedAudio[id] ??= []).push({ path: silentWav(), offset_ms: savedAudio[id].length * 60000 });
  setTimeout(() => void emit("recordings", id), 100);
}

function stopScript() {
  if (!live) throw "Nothing is recording";
  const id = live.id;
  live.timers.forEach(clearTimeout);
  live = null;
  send({ type: "state", meeting_id: id, state: "stopped" });
  return id;
}
// Tests connect in Settings; `__mockCalendarError` is what a failed sync says.
let calendarAccount: string | null = null;
const inMinutes = (n: number) => new Date(Date.now() + n * 60_000).toISOString();
const event = (id: string, title: string, start: number, solo = false) => ({
  id, title, start: inMinutes(start), end: inMinutes(start + 30),
  link: solo ? null : "https://meet.google.com/abc-defg-hij",
  attendees: (solo ? [] : [{ name: "Dana", email: "dana@example.com", reply: "accepted" }]) as Attendee[],
  series: null as string | null, organizer: solo ? null : "Dana", platform: (solo ? null : "google_meet") as Platform | null,
  place: null as string | null, agenda: null as string | null, attachments: [] as { title: string; url: string }[],
});
/** What each note is about. */
const noteEvents: Record<string, string> = {};
/** Minutes from now until `hour` tomorrow. */
const tomorrowAt = (hour: number) => (new Date().setHours(24 + hour, 0, 0, 0) - Date.now()) / 60_000;
const calendarEvents = [
  event("e1", "Renewal check-in", 5),
  event("e2", "Write the proposal", 5, true),
  event("e3", "Design review", tomorrowAt(10)),
  event("e4", "Planning", 3 * 24 * 60),
];
const consentPosts: Record<string, unknown> = {};
let settings: Settings = {
  server_url: null,
  appearance: "system",
  transcription: { engine: "local", model: "nova-3", language: "multi", keep_recordings: false, show_overlay: true },
  ai: { notes_model: "openai/gpt-6-sol", chat_model: "openai/gpt-6-sol" },
  consent: { post_in_chat: false, message: "I'm using Notabo to transcribe this meeting and take notes." },
  detection: { detect_meetings: true, zoom: true, meet: true, auto_stop: true, remind: true },
};
let deviceToken: string | null = null;
let signedInEmail: string | null = null;

const summary = (m: (typeof meetings)[number]): MeetingSummary => ({
  id: m.id,
  title: m.title,
  started_at: m.started_at,
  ended_at: m.ended_at,
  deleted_at: m.deleted_at,
  platform: m.platform ?? calendarEvents.find((e) => e.id === noteEvents[m.id])?.platform ?? null,
});

function testConnection(): ConnectionReport {
  const no = (message: string) => ({ ok: false, message });
  if (!settings.server_url)
    return { server: no("No server set. Add your Notabo server URL above."), deepgram: no("Needs a server connection"), openrouter: no("Needs a server connection") };
  if (!deviceToken)
    return { server: { ok: true, message: "Server reachable. Sign in to use it." }, deepgram: no("Needs sign-in"), openrouter: no("Needs sign-in") };
  return {
    server: { ok: true, message: "Connected and signed in" },
    deepgram: { ok: true, message: "Deepgram key works and can issue short-lived tokens" },
    openrouter: { ok: true, message: "OpenRouter key works ($50.00 credit left on this key)" },
  };
}

const demoPeople: Record<string, string[]> = {};

/** `?demo`: a week of made-up meetings, for looking at the screens. `?demo-quiet`: few of them, and nobody invited. */
function seedDemo() {
  const at = (daysAgo: number, h: number, min: number) => new Date(new Date().setHours(h - 24 * daysAgo, min, 0, 0)).toISOString();
  const add = (id: string, title: string, started_at: string, mins: number | null) =>
    meetings.push({
      id, title, started_at, ended_at: mins === null ? null : new Date(Date.parse(started_at) + mins * 60_000).toISOString(),
      platform: null, kind: null, calendar_event_id: null, template_id: null, raw_notes: "", deleted_at: null,
    });
  add("d9", "Interview, backend role", at(5, 16, 0), 45);
  add("d8", "Support handover", at(5, 10, 0), 31);
  add("d7", "Budget review", at(4, 14, 30), 52);
  add("d6", "Call with Priya", at(4, 9, 15), 18);
  add("d5", "Ideas for the January workshop", at(1, 17, 5), null);
  add("d4", "Hiring sync", at(1, 11, 30), 25);
  add("d3", "Acme renewal", at(1, 10, 0), 42);
  add("d2", "Weekly standup", at(0, 0, 9), 12);
  add("d1", "Roadmap planning", at(0, 0, 30), 58);
  const say = (min: number, speaker: string | null, text: string) => ({
    channel: speaker ? ("system" as const) : ("mic" as const), speaker, text, start_ms: min * 60_000,
  });
  transcripts.d1 = [
    say(20.9, "a", "Can we ship the French version before the renewal, or is that February?"),
    say(21.6, null, "February is safer. We still have two screens to translate, and nobody has checked the contract wording."),
    say(22.1, "b", "I can check the wording this week."),
    say(22.3, "b", "The screens are the slow part."),
    say(23.0, "a", "Then let's say the first week of February, and I'll tell the customer today."),
    say(23.8, null, "Good. I'll write up the two screens so Luis can start."),
    say(36.2, "a", "Search stays in January, but without filters."),
    say(39.4, "a", "I'd like to see it with real customer data first."),
    say(57.6, "b", "Works for me."),
  ];
  named["d1/a"] = "Maya";
  named["d1/b"] = "Luis";
  const line = (text: string, min?: number, mine = false): NoteBlock => ({
    text, ai_generated: !mine,
    sources: mine ? [{ kind: "raw_note", line: 0 }] : min === undefined ? [] : [{ kind: "transcript", start_ms: min * 60_000, end_ms: min * 60_000 + 300 }],
  });
  meetings.find((m) => m.id === "d1")!.enhanced = [
    line("### French version"),
    line("- Ships in the first week of February, after the renewal", 23.0),
    line("- Two screens still need translating, and the contract wording hasn't been checked", 21.6),
    line("- ask legal about the Quebec clause", undefined, true),
    line("### Search"),
    line("- Stays in the January release, without filters", 36.2),
    line("- Maya wants to see it with real customer data first", 39.4),
    line("### Action items"),
    line("- [ ] Me: write up the two missing screens", 23.8),
    line("- [ ] Luis: check the French contract wording", 22.1),
    line("- [ ] Maya: tell the customer about February", 23.0),
  ];
  demoPeople["d1"] = ["Maya", "Luis"];
  demoPeople["d2"] = ["Sam", "Ana"];
  demoPeople["d3"] = ["Ana", "Luis"];
  demoPeople["d4"] = ["Dana"];
  demoPeople["d6"] = ["Priya"];
  demoPeople["d7"] = ["Dana", "Maya", "Sam"];
  demoPeople["d8"] = ["Priya"];
  demoPeople["d9"] = ["Noor"];
  const where = { d2: "zoom", d3: "zoom", d4: "google_meet", d6: "phone", d7: "teams", d8: "slack", d9: "in_person" } as const;
  for (const m of meetings) m.platform = where[m.id as keyof typeof where] ?? null;
  settings.server_url = "https://notabo.example.com";
  const later = (id: string, title: string, start: number, mins: number, names: string[]) =>
    calendarEvents.push({ ...event(id, title, start), end: inMinutes(start + mins),
      attendees: names.map((name) => ({ name, email: `${name.toLowerCase()}@example.com`, reply: "accepted" as const })) });
  later("e5", "Pricing with Acme", 95, 45, ["Maya", "Luis", "Ana"]);
  later("e6", "1:1 with Sam", 190, 30, ["Sam"]);
  calendarEvents[calendarEvents.length - 1].platform = "zoom";
  later("e7", "Sprint planning", tomorrowAt(13), 60, ["Maya", "Luis", "Sam", "Ana", "Dana"]);
  const past = meetings.find((m) => m.id === "d1")!;
  calendarEvents.push({
    ...event("past1", "Roadmap planning", 0), start: at(0, 0, 30), end: at(0, 1, 15), series: "roadmap", place: "Room 4",
    attendees: [
      { name: "Maya", email: "maya@example.com", reply: "accepted" },
      { name: "Luis", email: "luis@example.com", reply: "accepted" },
      { name: "Ana", email: "ana@example.com", reply: "declined" },
      { name: null, email: "sam.lee@example.com", reply: "none" },
    ],
    organizer: "Maya",
    agenda: "1. French version: dates and what's left\n2. Search in January or later?\n3. Who tells the customer",
    attachments: [{ title: "Roadmap draft", url: "https://docs.example.com/roadmap" }],
  });
  noteEvents[past.id] = "past1";
  const chatted = (question: string, daysAgo: number, answer: string) =>
    savedChats.push({
      id: crypto.randomUUID(), title: question, updated_at: at(daysAgo, 0, 40),
      exchanges: [{
        question, label: null, answer, cites: { "1": { meeting_id: "d1", title: "Roadmap planning", span: [1_434_000, 1_434_300] } },
        meetings: [{ id: "d1", title: "Roadmap planning" }],
      }],
    });
  chatted("When does the French version ship?", 0, "In the first week of February, after the renewal [T1].");
  chatted("What did Maya ask for this week?", 1, "To see search with real customer data before it ships [T1].");
  chatted("/weekly-recap", 4, "- The budget is agreed\n- The French version moved to February [T1]");
  chatted("Which customers brought up pricing, and what did we tell each of them?", 6, "Only Acme, about the renewal [T1].");
  if (location.search === "?demo-quiet") {
    calendarEvents.length = 0;
    for (const [id, title, start, mins] of [
      ["q1", "Reading", 95, 60], ["q2", "Expense tracking", tomorrowAt(19.25), 15],
      ["q3", "French classes", tomorrowAt(19.5), 30], ["q4", "Reading", tomorrowAt(21.5), 60],
    ] as [string, string, number, number][])
      calendarEvents.push({ ...event(id, title, start, true), end: inMinutes(start + mins) });
    for (const k of Object.keys(demoPeople)) if (k !== "d3") delete demoPeople[k];
  }
  calendarEvents.sort((a, b) => a.start.localeCompare(b.start));
  calendarAccount = signedInEmail = "you@example.com";
  deviceToken = "demo";
}

type Args = Record<string, any>;

// The overlay (`/#overlay`), or with a card first: `/?show=detected#overlay`,
// `reminder` or `ending`. `&side=left` puts it on the other side.
const query = new URLSearchParams(location.search);
const overlayView: OverlayView = {
  side: query.get("side") === "left" ? "left" : "right",
  room: 600,
  recording: !query.has("show") || query.get("show") === "ending",
  detected: query.get("show") === "detected" ? { label: "Zoom", app: "zoom" } : null,
  reminder:
    query.get("show") === "reminder" ? { title: "Renewal check-in", start: inMinutes(0.75), until: inMinutes(5.75), can_join: true, app: "google_meet" } : null,
  ending: query.get("show") === "ending" ? { message: "Zoom call ended", remaining_ms: 15000, total_ms: 15000 } : null,
};
const mockIcon =
  "data:image/svg+xml," +
  encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#3f7d6b"/><circle cx="16" cy="16" r="6" fill="#fff"/></svg>');
const showOverlay = (change: Partial<OverlayView>) => {
  if (change.recording && !live) recordForOverlay();
  void emit("overlay", { ...Object.assign(overlayView, change) });
};
(window as any).__mockOverlay = showOverlay;
(window as any).__mockSolid = null;
function recordForOverlay() {
  const id = "overlay-note";
  meetings.push({
    id, title: "Weekly sync", started_at: new Date().toISOString(), ended_at: null, platform: null, kind: null,
    calendar_event_id: null, template_id: null, raw_notes: "", deleted_at: null,
  });
  setTimeout(() => startScript(id), 0);
  live = { id, paused: false, timers: [] };
}

export function install() {
  if (demo) seedDemo();
  if (location.hash === "#overlay" && overlayView.recording) recordForOverlay();
  mockIPC(async (cmd: string, args?: Args) => {
    const a = args ?? {};
    switch (cmd) {
      case "plugin:app|version":
        return "0.1.0-mock";
      case "create_meeting": {
        const m = {
          id: crypto.randomUUID(),
          title: a.title,
          started_at: new Date().toISOString(),
          ended_at: null,
          platform: null,
          kind: null,
          calendar_event_id: null,
          template_id: null,
          raw_notes: "",
          deleted_at: null,
        };
        meetings.push(m);
        return m;
      }
      case "get_meeting": {
        const m = meetings.find((x) => x.id === a.id);
        return m
          ? {
              meeting: m,
              raw_notes: m.raw_notes,
              enhanced_notes: m.enhanced ?? null,
              enhanced_edited: m.enhanced_edited ?? false,
              created_at: m.started_at,
              updated_at: m.started_at,
              deleted_at: m.deleted_at,
            }
          : null;
      }
      case "count_unnamed":
        return meetings.filter((m) => !m.deleted_at && m.title === "New note" && m.raw_notes).length;
      case "name_old_notes": {
        const old = meetings.filter((m) => !m.deleted_at && m.title === "New note" && m.raw_notes);
        for (const m of old) {
          m.title = "Pump repairs";
          void emit("note-linked", m.id);
        }
        return old.length;
      }
      case "rename_meeting": {
        const m = meetings.find((x) => x.id === a.id);
        if (m) m.title = a.title;
        return null;
      }
      case "set_raw_notes": {
        const m = meetings.find((x) => x.id === a.id);
        if (m) m.raw_notes = a.notes;
        return null;
      }
      case "get_transcript":
        return (transcripts[a.id] ?? []).map((t) => ({
          meeting_id: a.id, channel: t.channel, speaker: t.speaker ?? null, person_id: null,
          start_ms: t.start_ms, end_ms: t.start_ms + 300, text: t.text, is_final: true,
        }));
      case "get_speakers": {
        const labels = labelsOf(a.id);
        return labels.map((label, i) => {
          const name = named[`${a.id}/${label}`];
          return {
            label, person_id: name ?? null, named: !!name,
            // Tests set `__mockOneGuest` to the only person invited.
            name: name ?? (labels.length > 1 ? `Speaker ${i + 1}` : ((window as any).__mockOneGuest ?? "Them")),
          };
        });
      }
      case "speaker_candidates":
        return people.map((name) => ({
          id: name, name,
          here: name === "Dana" || labelsOf(a.id).some((l) => named[`${a.id}/${l}`] === name),
        }));
      case "name_speaker": {
        const name = a.person ?? a.name;
        if (name) named[`${a.id}/${a.label}`] = name;
        else delete named[`${a.id}/${a.label}`];
        if (name && !people.includes(name)) people.push(name);
        void emit("speakers", a.id);
        return null;
      }
      case "start_recording": {
        if (live) throw "Another note is recording. Stop it first.";
        startScript(a.id);
        // Tests set window.__mockConsent to "posted", "failed", "waiting" or "permission".
        const kind = (window as any).__mockConsent as string | undefined;
        if (kind) {
          const post = {
            meeting_id: a.id, app: "Zoom", message: settings.consent.message,
            posted: kind === "posted",
            waiting: kind === "waiting" || kind === "permission",
            reason: kind === "posted" ? null : kind === "permission"
              ? "Notabo isn't allowed to use Zoom. Allow it in System Settings › Privacy & Security › System & App Protection Override; Zoom is the only app it needs for this."
              : kind === "waiting" ? "The Google Meet tab isn't in front in its window." : "Zoom's chat box didn't appear.",
            needs_permission: kind === "permission",
          };
          setTimeout(() => {
            consentPosts[a.id] = post;
            void emit("consent", post);
          }, 200);
        }
        return null;
      }
      case "list_recordings":
        return savedAudio[a.id] ?? [];
      case "reveal_recording":
        if (!savedAudio[a.id]?.length) throw "This note has no saved audio";
        ((window as any).__revealed ??= []).push(a.id);
        return null;
      case "allow_call_apps":
        (window as any).__askedToAllow = true;
        return null;
      case "consent_status":
        return consentPosts[a.id] ?? null;
      case "pause_recording":
        if (!live) throw "Nothing is recording";
        live.paused = a.paused;
        send({ type: "state", meeting_id: live.id, state: a.paused ? "paused" : "recording" });
        return null;
      case "stop_recording": {
        const id = stopScript();
        saveAudio(id);
        const m = meetings.find((x) => x.id === id);
        // Like stop_and_enhance: edited notes aren't regenerated without asking.
        if (!(m?.enhanced && m.enhanced_edited)) void enhance(id);
        return null;
      }
      case "list_templates":
        return [...BUILT_IN, ...[...customTemplates].sort((x, y) => x.name.localeCompare(y.name))];
      case "save_template": {
        const t = a.template;
        if (!t.name.trim() || !t.instructions.trim()) throw "A template needs a name and instructions";
        const saved = { ...t, id: t.id || crypto.randomUUID(), built_in: false };
        customTemplates = [...customTemplates.filter((x) => x.id !== saved.id), saved];
        return saved;
      }
      case "delete_template":
        customTemplates = customTemplates.filter((x) => x.id !== a.id);
        for (const m of meetings) if (m.template_id === a.id) m.template_id = null;
        return null;
      case "set_note_template": {
        const m = meetings.find((x) => x.id === a.id);
        if (m) m.template_id = a.templateId;
        return null;
      }
      case "enhance_notes":
        return enhance(a.id);
      case "get_chat":
        return chats[a.id] ?? [];
      case "ask_library": {
        const said = meetings.filter((m) => !m.deleted_at && transcripts[m.id]?.length);
        if (!said.length) throw "There are no notes to look through yet";
        const m = said[said.length - 1];
        const lines = transcripts[m.id];
        const places: Place[] = lines.map((l) => ({ meeting_id: m.id, title: m.title, span: [l.start_ms, l.start_ms + 300] }));
        const n = Math.min(6, lines.length);
        const content = demo
          ? `You owe two things:\n- Write up the two missing screens, so Luis can start [T6]\n- Get back to Maya about search with real customer data [T8]`
          : `${a.recipeCommand ?? "They"} asked about pricing [T${n}].`;
        void emit("library-chat", { type: "started", run: a.run, places });
        for (const text of content.match(/.{1,16}/gs) ?? []) {
          await new Promise((r) => setTimeout(r, 25));
          void emit("library-chat", { type: "delta", run: a.run, text });
        }
        const answer: Omit<LibraryAnswer, "chat"> = {
          content,
          cites: Object.fromEntries(places.map((p, i) => [String(i + 1), p])),
          meetings: said.slice(-3).reverse().map((x) => ({ id: x.id, title: x.title })),
        };
        const label = a.recipeCommand && `/${a.recipeCommand}${a.question ? ` ${a.question}` : ""}`;
        let chat = savedChats.find((c) => c.id === a.chatId);
        if (!chat && !a.chatId) savedChats.push((chat = { id: crypto.randomUUID(), title: label ?? a.question, updated_at: "", exchanges: [] }));
        if (chat) {
          chat.updated_at = new Date().toISOString();
          chat.exchanges.push({ question: a.question, label, answer: content, cites: answer.cites, meetings: answer.meetings });
        }
        return { ...answer, chat: chat?.id ?? null };
      }
      case "list_library_chats":
        return savedChats.map(({ id, title, updated_at }) => ({ id, title, updated_at })).sort((x, y) => y.updated_at.localeCompare(x.updated_at));
      case "get_library_chat":
        return savedChats.find((c) => c.id === a.chatId)?.exchanges ?? [];
      case "delete_library_chat":
        savedChats.splice(savedChats.findIndex((c) => c.id === a.chatId), 1);
        return null;
      case "ask_meeting":
        return ask(a.id, a.question, a.recipeCommand);
      case "list_recipes":
        return [...BUILT_IN_RECIPES, ...[...customRecipes].sort((x, y) => x.slash_command.localeCompare(y.slash_command))];
      case "save_recipe": {
        const r = a.recipe as Recipe;
        const cmd = r.slash_command.trim().replace(/^\//, "").toLowerCase().replace(/[ _]/g, "-");
        if (!r.name.trim() || !r.prompt.trim()) throw "A recipe needs a name and a prompt";
        if (!/^[a-z0-9-]+$/.test(cmd)) throw "The command can use only letters, numbers and dashes, like /follow-up";
        if (BUILT_IN_RECIPES.some((b) => b.slash_command === cmd)) throw `/${cmd} is a built-in recipe; pick another command`;
        if (customRecipes.some((c) => c.slash_command === cmd && c.id !== r.id)) throw `You already have a /${cmd} recipe`;
        const saved = { ...r, slash_command: cmd, id: r.id || crypto.randomUUID(), built_in: false };
        customRecipes = [...customRecipes.filter((x) => x.id !== saved.id), saved];
        return saved;
      }
      case "delete_recipe":
        customRecipes = customRecipes.filter((x) => x.id !== a.id);
        return null;
      case "save_enhanced_notes": {
        const m = meetings.find((x) => x.id === a.id);
        if (m) {
          m.enhanced = a.blocks;
          m.enhanced_edited = true;
        }
        return null;
      }
      case "discard_recording": {
        const id = stopScript();
        saveAudio(id);
        const m = meetings.find((x) => x.id === id);
        if (m) m.deleted_at = new Date().toISOString();
        return null;
      }
      // Real logos come from the Mac or from Google; this one is made up.
      case "app_icon":
        // The demo shows the real ones, from files kept out of git, if they're there.
        if (demo) {
          const file = `/reference/icons/${a.of}.png`;
          return (await fetch(file)).headers.get("content-type")?.startsWith("image/") ? file : null;
        }
        return (window as any).__mockIcons?.[a.of] ?? mockIcon;
      case "overlay_view":
        return { ...overlayView };
      case "overlay_solid":
        (window as any).__mockSolid = a.areas;
        return null;
      case "drag_popup":
      case "open_recording_note":
        ((window as any).__overlayCalls ??= []).push(cmd);
        return null;
      case "join_reminder":
        ((window as any).__overlayCalls ??= []).push(`${cmd} ${a.takeNotes}`);
        if ((window as any).__mockJoinError) throw (window as any).__mockJoinError;
        showOverlay({ reminder: null, recording: a.takeNotes });
        return null;
      case "dismiss_reminder":
      case "snooze_reminder":
        ((window as any).__overlayCalls ??= []).push(cmd);
        showOverlay({ reminder: null });
        return null;
      case "take_notes_for_detected":
        ((window as any).__overlayCalls ??= []).push(cmd);
        showOverlay({ detected: null, recording: true });
        return null;
      case "dismiss_detected":
        ((window as any).__overlayCalls ??= []).push(cmd);
        showOverlay({ detected: null });
        return null;
      case "keep_recording":
        ((window as any).__overlayCalls ??= []).push(cmd);
        showOverlay({ ending: null });
        return null;
      case "recording_status":
        return live ? { meeting_id: live.id, paused: live.paused, elapsed_secs: 1 } : null;
      case "who_was_in":
        return demoPeople;
      case "list_meetings":
        return meetings.filter((m) => !m.deleted_at).map(summary).reverse().slice(a.offset, a.offset + a.limit);
      case "list_trash":
        return meetings.filter((m) => m.deleted_at).map(summary);
      case "trash_meeting":
      case "restore_meeting": {
        const m = meetings.find((x) => x.id === a.id);
        if (m) m.deleted_at = cmd === "trash_meeting" ? new Date().toISOString() : null;
        return null;
      }
      case "empty_trash": {
        const n = meetings.filter((m) => m.deleted_at).length;
        for (let i = meetings.length - 1; i >= 0; i--) if (meetings[i].deleted_at) meetings.splice(i, 1);
        return n;
      }
      case "search": {
        // Rough stand-in for FTS5: case-insensitive substring over each field.
        const q = String(a.query).trim().toLowerCase();
        if (!q) return [];
        const hits: { meeting_id: string; field: string; snippet: string }[] = [];
        const mark = (text: string) => {
          const i = text.toLowerCase().indexOf(q);
          return i < 0 ? null : `${text.slice(Math.max(0, i - 30), i)}[${text.slice(i, i + q.length)}]${text.slice(i + q.length, i + q.length + 30)}`;
        };
        for (const m of meetings.filter((x) => !x.deleted_at)) {
          const fields: [string, string][] = [
            ["title", m.title],
            ["notes", m.raw_notes],
            ["transcript", (transcripts[m.id] ?? []).map((t) => t.text).join(" ")],
          ];
          for (const [field, text] of fields) {
            const snippet = mark(text);
            if (snippet) hits.push({ meeting_id: m.id, field, snippet });
          }
        }
        return hits.slice(0, a.limit);
      }
      case "app_status":
        return { db_error: null, server_connected: Boolean(settings.server_url && deviceToken) };
      case "get_settings":
        return {
          settings,
          device_token_saved: deviceToken !== null,
          signed_in_email: signedInEmail,
          dev_server_url: null,
          dev_device_token: false,
        };
      case "save_settings": {
        const url: string | null = a.settings.server_url;
        if (url && !(url.startsWith("https://") || url.startsWith("http://localhost") || url.startsWith("http://127.0.0.1")))
          throw "The server URL must start with https:// (http:// only for localhost)";
        settings = a.settings;
        return null;
      }
      case "calendar_view":
        return {
          account: calendarAccount,
          error: (window as any).__mockCalendarError ?? null,
          upcoming: calendarAccount ? calendarEvents.filter((e) => e.id !== "past1") : [],
        };
      case "refresh_calendar":
        await new Promise((r) => setTimeout(r, 400));
        // Tests put a meeting in the calendar that hasn't been read yet.
        calendarEvents.push(...((window as any).__mockNewEvents ?? []).splice(0).map((title: string) => event(title, title, tomorrowAt(15))));
        return null;
      case "connect_calendar":
        if (!deviceToken) throw "Sign in to your Notabo server first";
        calendarAccount = "you@example.com";
        void emit("calendar");
        return null;
      case "disconnect_calendar":
        calendarAccount = null;
        void emit("calendar");
        return null;
      case "open_event": {
        const e = calendarEvents.find((x) => x.id === a.id)!;
        const known = meetings.find((x) => x.calendar_event_id === e.id && !x.deleted_at);
        if (known) return known.id;
        const m = {
          id: crypto.randomUUID(), title: e.title, started_at: new Date().toISOString(), ended_at: null, platform: null,
          kind: null, calendar_event_id: e.id, template_id: null, raw_notes: "", deleted_at: null,
        };
        meetings.push(m);
        noteEvents[m.id] = e.id;
        return m.id;
      }
      case "note_details": {
        const event = calendarEvents.find((e) => e.id === noteEvents[a.id]) ?? null;
        const previous = event?.series ? meetings.find((m) => m.id === "d7") : undefined;
        return { event, platform: event?.platform ?? null, previous: previous ? summary(previous) : null };
      }
      case "event_choices":
        return calendarAccount ? calendarEvents.slice(0, 8) : [];
      case "choose_event": {
        const m = meetings.find((x) => x.id === a.id)!;
        const to = calendarEvents.find((e) => e.id === a.event);
        const from = calendarEvents.find((e) => e.id === noteEvents[a.id]);
        if (to) noteEvents[a.id] = to.id;
        else delete noteEvents[a.id];
        if (m.title === "New note" || m.title === from?.title) m.title = to?.title ?? "New note";
        void emit("note-linked", a.id);
        return null;
      }
      case "sign_in_with_google":
        // The real command opens Google in the browser; here it succeeds at once.
        if (!settings.server_url) throw "Add your Notabo server URL first";
        deviceToken = "pss_mock_session";
        signedInEmail = "you@example.com";
        return signedInEmail;
      case "sign_out":
        deviceToken = null;
        signedInEmail = null;
        return null;
      case "test_connection":
        return testConnection();
      default:
        throw `mock backend: unhandled command ${cmd}`;
    }
  }, { shouldMockEvents: true });
}

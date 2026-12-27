// Typed wrappers for the meeting-chat commands in src-tauri/src/commands.rs,
// and the "chat" event they emit while an answer streams.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
  /** Shown instead of `content` (a recipe run: "/action-items"). */
  label?: string | null;
  /** Where each `[T#]` points, pinned when the answer was written. */
  cites: Record<string, [number, number]>;
  created_at: string;
}

/** `spans[i]` is the [start_ms, end_ms] that `[T{i+1}]` refers to. */
export type Spans = [number, number][];

export type ChatEvent =
  | { type: "started"; meeting_id: string; spans: Spans }
  | { type: "delta"; meeting_id: string; text: string }
  | { type: "done"; meeting_id: string; message: ChatMessage }
  | { type: "error"; meeting_id: string; message: string };

export const chat = {
  get: (id: string) => invoke<ChatMessage[]>("get_chat", { id }),
  /** `recipeCommand` runs that recipe; `question` is then extra instructions. */
  ask: (id: string, question: string, recipeCommand: string | null = null) =>
    invoke<ChatMessage>("ask_meeting", { id, question, recipeCommand }),
};

/** Where a `[T#]` in an answer about several meetings points. */
export interface Place {
  meeting_id: string;
  title: string;
  /** The moment in the transcript; a line from the notes may not have one. */
  span: [number, number] | null;
}

/** An answer from src-tauri/src/library.rs. */
export interface LibraryAnswer {
  /** The saved chat it's in; null if that was deleted meanwhile. */
  chat: string | null;
  content: string;
  cites: Record<string, Place>;
  /** The meetings it was answered from, best first. */
  meetings: { id: string; title: string }[];
}

/** A saved chat about all meetings. */
export interface SavedChat {
  id: string;
  /** The first question. */
  title: string;
  updated_at: string;
}

/** A question in a saved chat, and its answer. */
export interface Exchange extends Pick<LibraryAnswer, "cites" | "meetings"> {
  question: string;
  label: string | null;
  answer: string;
}

export type LibraryEvent =
  | { type: "started"; run: number; places: Place[] }
  | { type: "delta"; run: number; text: string };

export const library = {
  /** `previous`: the meetings the last answer came from. Saved in `chatId`, or in a new chat. */
  ask: (run: number, question: string, recipeCommand: string | null, history: [string, string][], previous: string[], chatId: string | null) =>
    invoke<LibraryAnswer>("ask_library", { run, question, recipeCommand, history, previous, chatId }),
  /** The last one used first. */
  chats: () => invoke<SavedChat[]>("list_library_chats"),
  get: (chatId: string) => invoke<Exchange[]>("get_library_chat", { chatId }),
  remove: (chatId: string) => invoke<void>("delete_library_chat", { chatId }),
  onEvent: (handler: (e: LibraryEvent) => void) => listen<LibraryEvent>("library-chat", (e) => handler(e.payload)),
};

export function onChat(handler: (e: ChatEvent) => void): Promise<UnlistenFn> {
  return listen<ChatEvent>("chat", (e) => handler(e.payload));
}

export type Piece = { text: string } | { cite: number[] };

/**
 * Splits an answer into text and citations (1-based line numbers). Accepts
 * `[T3]`, `[T3,T5]` and ranges like `[T3-T5]`; matches crates/notabo-llm/src/chat.rs `cited`.
 */
export function pieces(text: string): Piece[] {
  const out: Piece[] = [];
  const re = /\s*\[(T\d+(?:\s*[,\-–]\s*T?\d+)*)\]/g;
  let last = 0;
  for (const m of text.matchAll(re)) {
    if (m.index! > last) out.push({ text: text.slice(last, m.index) });
    const ids: number[] = [];
    for (const part of m[1].split(",")) {
      const [a, b] = part.split(/[-–]/).map((n) => Number(n.trim().replace(/^T/, "")));
      for (let n = a; n <= (b !== undefined && b >= a && b - a < 200 ? b : a); n++) ids.push(n);
    }
    out.push({ cite: ids });
    last = m.index! + m[0].length;
  }
  if (last < text.length) out.push({ text: text.slice(last) });
  return out;
}

/** The answer without `[T#]` tags, for copying or adding to notes. */
export function plain(text: string): string {
  return pieces(text)
    .map((p) => ("text" in p ? p.text : ""))
    .join("")
    .trim();
}

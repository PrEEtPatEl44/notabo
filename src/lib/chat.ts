// Typed wrappers for the meeting-chat commands in src-tauri/src/commands.rs,
// and the "chat" event they emit while an answer streams.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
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
  get: (id: string) => invoke<{ messages: ChatMessage[]; spans: Spans }>("get_chat", { id }),
  ask: (id: string, question: string) => invoke<ChatMessage>("ask_meeting", { id, question }),
};

export function onChat(handler: (e: ChatEvent) => void): Promise<UnlistenFn> {
  return listen<ChatEvent>("chat", (e) => handler(e.payload));
}

export type Piece = { text: string } | { cite: number[] };

/** Splits an answer into text and `[T3,T4]` citations (1-based line numbers). */
export function pieces(text: string): Piece[] {
  const out: Piece[] = [];
  const re = /\s*\[(T\d+(?:\s*,\s*T\d+)*)\]/g;
  let last = 0;
  for (const m of text.matchAll(re)) {
    if (m.index! > last) out.push({ text: text.slice(last, m.index) });
    out.push({ cite: m[1].split(",").map((t) => Number(t.trim().slice(1))) });
    last = m.index! + m[0].length;
  }
  if (last < text.length) out.push({ text: text.slice(last) });
  return out;
}

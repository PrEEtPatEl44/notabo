// Typed wrappers for the enhanced-notes commands in src-tauri/src/commands.rs,
// and the "enhance" event they emit while writing.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { NoteBlock } from "./store";

export type EnhanceEvent =
  | { type: "started"; meeting_id: string }
  | { type: "delta"; meeting_id: string; text: string }
  | { type: "done"; meeting_id: string; blocks: NoteBlock[] }
  | { type: "error"; meeting_id: string; message: string };

export const notes = {
  enhance: (id: string) => invoke<NoteBlock[]>("enhance_notes", { id }),
  saveEnhanced: (id: string, blocks: NoteBlock[]) => invoke<void>("save_enhanced_notes", { id, blocks }),
};

export function onEnhance(handler: (e: EnhanceEvent) => void): Promise<UnlistenFn> {
  return listen<EnhanceEvent>("enhance", (e) => handler(e.payload));
}

/** Hides the `[T1,N2]` source tags while notes are still streaming in. */
export function stripTags(text: string): string {
  return text.replace(/\s*\[(?:[TN]\d+\s*,?\s*)+\]/g, "");
}

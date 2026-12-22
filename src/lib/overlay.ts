// Typed wrappers for the overlay and popup commands in src-tauri/src/overlay.rs
// and panel.rs.
import type { PointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";

export const overlay = {
  expand: (expanded: boolean) => invoke<void>("overlay_expand", { expanded }),
  openNote: () => invoke<void>("open_recording_note"),
  /** Moves this popup with the mouse until its button is released. */
  drag: () => invoke<void>("drag_popup"),
};

/** Lets a popup be dragged by this element, though not by buttons in it.
 *  (Popups are panels, which `data-tauri-drag-region` doesn't move.) */
export const dragHandle = {
  onPointerDown: (e: PointerEvent) => {
    if (e.button === 0 && !(e.target as Element).closest("button")) void overlay.drag();
  },
};

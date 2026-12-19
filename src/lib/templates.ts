// Typed wrappers for the template commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";

export interface Template {
  id: string;
  name: string;
  instructions: string;
  built_in: boolean;
}

export const GENERAL = "general";

export const templates = {
  list: () => invoke<Template[]>("list_templates"),
  /** Creates (empty id) or updates a custom template. */
  save: (template: Template) => invoke<Template>("save_template", { template }),
  remove: (id: string) => invoke<void>("delete_template", { id }),
  /** `null` means the default (General). */
  setForNote: (id: string, templateId: string | null) =>
    invoke<void>("set_note_template", { id, templateId }),
};

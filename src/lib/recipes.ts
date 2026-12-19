// Typed wrappers for the recipe commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";

export type RecipeScope = "single_meeting" | "multi_meeting";

export interface Recipe {
  id: string;
  slash_command: string;
  name: string;
  prompt: string;
  scope: RecipeScope;
  built_in: boolean;
}

export const recipes = {
  list: () => invoke<Recipe[]>("list_recipes"),
  /** Creates (empty id) or updates a custom recipe. */
  save: (recipe: Recipe) => invoke<Recipe>("save_recipe", { recipe }),
  remove: (id: string) => invoke<void>("delete_recipe", { id }),
};

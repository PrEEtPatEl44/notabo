// Typed wrappers for the settings commands in src-tauri/src/commands.rs.
// Credentials (the Google sign-in session, or a device token) are write-only
// from the UI: they live in the Keychain and never reach JavaScript.
import { invoke } from "@tauri-apps/api/core";

export type Appearance = "system" | "light" | "dark";
export type TranscriptionProvider = "deepgram" | "openrouter" | "local";

export interface Settings {
  server_url: string | null;
  appearance: Appearance;
  transcription: { provider: TranscriptionProvider; model: string; language: string; keep_recordings: boolean; show_overlay: boolean };
  ai: { notes_model: string; chat_model: string };
  consent: { post_in_chat: boolean; message: string };
  detection: { detect_meetings: boolean; zoom: boolean; meet: boolean; auto_stop: boolean; remind: boolean };
}

export interface SettingsView {
  settings: Settings;
  device_token_saved: boolean;
  /** The Google account this Mac signed in with. */
  signed_in_email: string | null;
  /** Dev builds only: values read from .env. */
  dev_server_url: string | null;
  dev_device_token: boolean;
}

export interface Check {
  ok: boolean;
  message: string;
}

export interface ConnectionReport {
  server: Check;
  deepgram: Check;
  openrouter: Check;
}

export interface AppStatus {
  db_error: string | null;
  server_connected: boolean;
}

export const settingsApi = {
  appStatus: () => invoke<AppStatus>("app_status"),
  get: () => invoke<SettingsView>("get_settings"),
  save: (settings: Settings) => invoke<void>("save_settings", { settings }),
  testConnection: () => invoke<ConnectionReport>("test_connection"),
  /** Opens Google in the browser; resolves with the signed-in email. */
  signInWithGoogle: () => invoke<string>("sign_in_with_google"),
  signOut: () => invoke<void>("sign_out"),
};

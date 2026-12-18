// Typed wrappers for the settings commands in src-tauri/src/commands.rs.
// The device token is write-only from the UI: it goes to the Keychain and
// is never read back into JavaScript.
import { invoke } from "@tauri-apps/api/core";

export type TranscriptionProvider = "deepgram" | "openrouter" | "local";

export interface Settings {
  server_url: string | null;
  transcription: { provider: TranscriptionProvider; model: string; language: string; keep_recordings: boolean };
  ai: { notes_model: string; chat_model: string };
  consent: { enabled: boolean; message: string };
  detection: { detect_meetings: boolean; auto_stop: boolean };
}

export interface SettingsView {
  settings: Settings;
  device_token_saved: boolean;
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
  setDeviceToken: (token: string) => invoke<void>("set_device_token", { token }),
  clearDeviceToken: () => invoke<void>("clear_device_token"),
  testConnection: () => invoke<ConnectionReport>("test_connection"),
};

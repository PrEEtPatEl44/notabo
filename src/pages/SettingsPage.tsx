import { useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { calendar, onCalendar, type CalendarView } from "../lib/calendar";
import { templates as templatesApi, type Template } from "../lib/templates";
import {
  settingsApi,
  type Appearance,
  type Check,
  type ConnectionReport,
  type Settings,
  type SettingsView,
} from "../lib/settings";

const APPEARANCES: [Appearance, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

const LANGUAGES: [string, string][] = [
  ["multi", "Detect automatically"],
  ["en", "English"],
  ["es", "Spanish"],
  ["fr", "French"],
  ["de", "German"],
  ["hi", "Hindi"],
  ["pt", "Portuguese"],
  ["ja", "Japanese"],
];

export function SettingsPage({ onChanged }: { onChanged?: () => void }) {
  const [view, setView] = useState<SettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [version, setVersion] = useState<string>("");

  useEffect(() => {
    settingsApi.get().then(setView, (e) => setError(String(e)));
    getVersion().then(setVersion, () => setVersion(""));
  }, []);

  if (!view) {
    return (
      <div className="page">
        <h1 className="display">Settings</h1>
        {error && <p className="form-error">{error}</p>}
      </div>
    );
  }

  const s = view.settings;
  async function save(next: Settings) {
    setView((v) => (v ? { ...v, settings: next } : v));
    try {
      await settingsApi.save(next);
      setError(null);
      setSaved(true);
      setTimeout(() => setSaved(false), 1200);
      onChanged?.();
    } catch (e) {
      setError(String(e));
    }
  }
  const update = (patch: (draft: Settings) => void) => {
    const next: Settings = structuredClone(s);
    patch(next);
    void save(next);
  };

  return (
    <div className="page settings">
      <div className="settings__head">
        <h1 className="display">Settings</h1>
        <span className="muted settings__saved" aria-live="polite">
          {saved ? "Saved" : ""}
        </span>
      </div>
      {error && (
        <p className="form-error" role="alert">
          {error}
        </p>
      )}

      <section className="settings__section">
        <h2 className="section-label">Appearance</h2>
        <div className="switch" role="group" aria-label="Appearance">
          {APPEARANCES.map(([value, name]) => (
            <button
              key={value}
              className="switch__side"
              aria-pressed={s.appearance === value}
              onClick={() => update((d) => (d.appearance = value))}
            >
              {name}
            </button>
          ))}
        </div>
      </section>

      <ServerSection
        view={view}
        onUrl={(url) => update((d) => (d.server_url = url || null))}
        onTokenChanged={async () => {
          setView(await settingsApi.get());
          onChanged?.();
        }}
      />

      <CalendarSection
        remind={s.detection.remind}
        onRemind={(v) => update((d) => (d.detection.remind = v))}
      />

      <section className="settings__section">
        <h2 className="section-label">Transcription</h2>
        <Field label="Provider">
          <select
            value={s.transcription.provider}
            onChange={(e) =>
              update((d) => (d.transcription.provider = e.target.value as Settings["transcription"]["provider"]))
            }
          >
            <option value="deepgram">Deepgram (through your server)</option>
            <option value="openrouter" disabled>
              OpenRouter (coming soon)
            </option>
            <option value="local" disabled>
              On this Mac (coming soon)
            </option>
          </select>
        </Field>
        <Field label="Model">
          <TextInput value={s.transcription.model} onCommit={(v) => update((d) => (d.transcription.model = v || "nova-3"))} />
        </Field>
        <Field label="Language">
          <select value={s.transcription.language} onChange={(e) => update((d) => (d.transcription.language = e.target.value))}>
            {LANGUAGES.map(([code, name]) => (
              <option key={code} value={code}>
                {name}
              </option>
            ))}
          </select>
        </Field>
        <Toggle
          label="Save meeting audio on this Mac"
          checked={s.transcription.keep_recordings}
          onChange={(v) => update((d) => (d.transcription.keep_recordings = v))}
        />
        <Toggle
          label="Hide Porridge and show a small overlay while recording"
          checked={s.transcription.show_overlay}
          onChange={(v) => update((d) => (d.transcription.show_overlay = v))}
        />
      </section>

      <section className="settings__section">
        <h2 className="section-label">AI models</h2>
        <p className="muted settings__hint">OpenRouter model IDs, used through your server.</p>
        <Field label="Notes">
          <TextInput value={s.ai.notes_model} onCommit={(v) => update((d) => (d.ai.notes_model = v || "openai/gpt-6-sol"))} />
        </Field>
        <Field label="Chat">
          <TextInput value={s.ai.chat_model} onCommit={(v) => update((d) => (d.ai.chat_model = v || "openai/gpt-6-sol"))} />
        </Field>
      </section>

      <TemplatesSection />

      <section className="settings__section">
        <h2 className="section-label">Consent message</h2>
        <Toggle
          label="Post this message to everyone in the Zoom or Google Meet chat when a note starts recording"
          checked={s.consent.post_in_chat}
          onChange={(v) => update((d) => (d.consent.post_in_chat = v))}
        />
        <textarea
          className="settings__textarea"
          rows={2}
          disabled={!s.consent.post_in_chat}
          defaultValue={s.consent.message}
          aria-label="Consent message"
          onBlur={(e) => {
            const v = e.target.value.trim();
            if (v && v !== s.consent.message) update((d) => (d.consent.message = v));
          }}
        />
      </section>

      <section className="settings__section">
        <h2 className="section-label">Detection</h2>
        <Toggle
          label="Notice Zoom and Google Meet calls and offer to take notes"
          checked={s.detection.detect_meetings}
          onChange={(v) => update((d) => (d.detection.detect_meetings = v))}
        />
        {s.detection.detect_meetings && (
          <div className="settings__sub">
            <Toggle
              label="Zoom"
              checked={s.detection.zoom}
              onChange={(v) => update((d) => (d.detection.zoom = v))}
            />
            <Toggle
              label="Google Meet (Chrome, Arc, Edge, Brave, Safari)"
              checked={s.detection.meet}
              onChange={(v) => update((d) => (d.detection.meet = v))}
            />
            <p className="settings__hint">
              To spot a Meet call, Porridge asks your browser whether a meet.google.com call is open. macOS asks
              once per browser for permission. Porridge only learns yes or no, never your other tabs.
            </p>
          </div>
        )}
        <Toggle
          label="Stop transcribing by itself when the call ends, after 15 minutes of silence, or when the Mac sleeps"
          checked={s.detection.auto_stop}
          onChange={(v) => update((d) => (d.detection.auto_stop = v))}
        />
      </section>

      <section className="settings__section">
        <h2 className="section-label">About</h2>
        <p className="muted">Porridge {version && `version ${version}`}</p>
        <p className="muted settings__hint">
          Your notes and transcripts are stored on this Mac. Provider keys stay on your server; this Mac only holds your
          sign-in, in the Keychain.
        </p>
      </section>
    </div>
  );
}

function ServerSection({
  view,
  onUrl,
  onTokenChanged,
}: {
  view: SettingsView;
  onUrl: (url: string) => void;
  onTokenChanged: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const [report, setReport] = useState<ConnectionReport | null>(null);
  const [accountError, setAccountError] = useState<string | null>(null);

  async function signIn() {
    setSigningIn(true);
    setAccountError(null);
    setReport(null);
    try {
      await settingsApi.signInWithGoogle();
      await onTokenChanged();
    } catch (e) {
      setAccountError(String(e));
    } finally {
      setSigningIn(false);
    }
  }

  async function signOut() {
    setAccountError(null);
    setReport(null);
    try {
      await settingsApi.signOut();
      await onTokenChanged();
    } catch (e) {
      setAccountError(String(e));
    }
  }

  async function test() {
    setBusy(true);
    setReport(null);
    try {
      setReport(await settingsApi.testConnection());
      // The test forgets a revoked sign-in; refresh the Account row.
      await onTokenChanged();
    } finally {
      setBusy(false);
    }
  }

  let account: React.ReactNode;
  if (view.signed_in_email) {
    account = (
      <div className="settings__row">
        <span>
          Signed in as <strong>{view.signed_in_email}</strong>
        </span>
        <button className="btn btn--soft" onClick={signOut}>
          Sign out
        </button>
      </div>
    );
  } else if (view.device_token_saved) {
    account = (
      <div className="settings__row">
        <span className="muted">Using a device token from the Keychain</span>
        <button className="btn btn--soft" onClick={signOut}>
          Remove
        </button>
      </div>
    );
  } else {
    account = (
      <div className="settings__row">
        <button className="btn btn--primary" onClick={signIn} disabled={signingIn}>
          {signingIn ? "Waiting for Google…" : "Sign in with Google"}
        </button>
        {signingIn && <span className="muted">Finish signing in in your browser.</span>}
        {!signingIn && view.dev_device_token && <span className="muted">Using the device token from .env (dev)</span>}
      </div>
    );
  }

  return (
    <section className="settings__section">
      <h2 className="section-label">Server</h2>
      <p className="muted settings__hint">
        Your Porridge server holds the Deepgram and OpenRouter keys. See docs/SELF-HOSTING.md to run one.
      </p>
      <Field label="Server URL">
        <TextInput
          value={view.settings.server_url ?? ""}
          placeholder={view.dev_server_url ?? "https://porridge.example.com"}
          onCommit={onUrl}
        />
      </Field>
      <div className="field">
        <span className="field__label">Account</span>
        <span className="field__control">{account}</span>
      </div>
      {accountError && (
        <p className="form-error" role="alert">
          {accountError}
        </p>
      )}
      <div className="settings__row" style={{ marginTop: 12 }}>
        <button className="btn btn--soft" onClick={test} disabled={busy}>
          {busy ? "Testing…" : "Test connection"}
        </button>
      </div>
      {report && (
        <ul className="checks" aria-label="Connection test results">
          <CheckRow name="Server" check={report.server} />
          <CheckRow name="Deepgram" check={report.deepgram} />
          <CheckRow name="OpenRouter" check={report.openrouter} />
        </ul>
      )}
    </section>
  );
}

function CalendarSection({ remind, onRemind }: { remind: boolean; onRemind: (on: boolean) => void }) {
  const [view, setView] = useState<CalendarView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const load = () => calendar.view().then(setView, (e) => setError(String(e)));
    load();
    const unlisten = onCalendar(load);
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const problem = error ?? view?.error;
  return (
    <section className="settings__section">
      <h2 className="section-label">Calendar</h2>
      <p className="muted settings__hint">
        Shows your next meetings on Home and names notes after them. Porridge can only read your main calendar, and
        your events stay on this Mac.
      </p>
      <div className="settings__row">
        {view?.account ? (
          <>
            <span>
              Google Calendar: <strong>{view.account}</strong>
            </span>
            <button className="btn btn--soft" onClick={() => run(calendar.disconnect)} disabled={busy}>
              Disconnect
            </button>
          </>
        ) : (
          <>
            <button className="btn btn--soft" onClick={() => run(calendar.connect)} disabled={busy}>
              {busy ? "Waiting for Google…" : "Connect Google Calendar"}
            </button>
            {busy && <span className="muted">Finish in your browser.</span>}
          </>
        )}
      </div>
      {view?.account && (
        <Toggle
          label="Offer to join and take notes a minute before meetings with other people"
          checked={remind}
          onChange={onRemind}
        />
      )}
      {problem && (
        <p className="form-error" role="alert">
          {problem}
        </p>
      )}
    </section>
  );
}

function CheckRow({ name, check }: { name: string; check: Check }) {
  return (
    <li className="check" data-ok={check.ok}>
      <span className="check__dot" aria-hidden />
      <strong>{name}</strong>
      <span className="muted">{check.message}</span>
    </li>
  );
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="field">
      <span className="field__label">{label}</span>
      <span className="field__control">{children}</span>
    </label>
  );
}

/** Saves when the field loses focus or Enter is pressed, not on every keystroke. */
function TextInput({
  value,
  placeholder,
  onCommit,
}: {
  value: string;
  placeholder?: string;
  onCommit: (v: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const last = useRef(value);
  useEffect(() => {
    setDraft(value);
    last.current = value;
  }, [value]);
  const commit = () => {
    const v = draft.trim();
    if (v !== last.current) {
      last.current = v;
      onCommit(v);
    }
  };
  return (
    <input
      className="input"
      value={draft}
      placeholder={placeholder}
      spellCheck={false}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
    />
  );
}

function Toggle({ label, checked, onChange }: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="toggle">
      <input type="checkbox" role="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      <span className="toggle__track" aria-hidden />
      <span>{label}</span>
    </label>
  );
}

const EMPTY: Template = { id: "", name: "", instructions: "", built_in: false };

/** Built-in templates (read-only, can be duplicated) and custom ones. */
function TemplatesSection() {
  const [list, setList] = useState<Template[] | null>(null);
  const [draft, setDraft] = useState<Template | null>(null);
  const [error, setError] = useState<string | null>(null);
  const refresh = () => templatesApi.list().then(setList, (e) => setError(String(e)));
  useEffect(() => {
    refresh();
  }, []);
  const save = async () => {
    if (!draft) return;
    try {
      await templatesApi.save(draft);
      setDraft(null);
      setError(null);
      refresh();
    } catch (e) {
      setError(String(e));
    }
  };
  return (
    <section className="settings__section" aria-label="Templates">
      <h2 className="section-label">Templates</h2>
      <p className="muted settings__hint">How enhanced notes are structured. Pick one per note, or type / in your notes.</p>
      <ul className="tpllist">
        {list?.map((t) => (
          <li key={t.id}>
            <span>
              {t.name}
              {t.built_in && <span className="muted"> · built-in</span>}
            </span>
            <span className="tpllist__actions">
              {t.built_in ? (
                <button
                  className="linkbtn"
                  onClick={() => setDraft({ ...EMPTY, name: `${t.name} (copy)`, instructions: t.instructions })}
                >
                  Duplicate
                </button>
              ) : (
                <>
                  <button className="linkbtn" onClick={() => setDraft(t)} aria-label={`Edit ${t.name}`}>
                    Edit
                  </button>
                  <button
                    className="linkbtn"
                    aria-label={`Delete ${t.name}`}
                    onClick={() => templatesApi.remove(t.id).then(refresh, (e) => setError(String(e)))}
                  >
                    Delete
                  </button>
                </>
              )}
            </span>
          </li>
        ))}
      </ul>
      {draft ? (
        <div className="tplform">
          <label className="field">
            <span className="field__label">Name</span>
            <input value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
          </label>
          <label className="field">
            <span className="field__label">Instructions</span>
            <textarea
              rows={5}
              value={draft.instructions}
              placeholder="Purpose, sections, length and style, e.g. Sections: ### Decisions, ### Risks, ### Action items. Short bullets."
              onChange={(e) => setDraft({ ...draft, instructions: e.target.value })}
            />
          </label>
          <div className="tplform__buttons">
            <button className="btn btn--primary" onClick={save}>
              Save template
            </button>
            <button className="btn btn--soft" onClick={() => setDraft(null)}>
              Cancel
            </button>
          </div>
        </div>
      ) : (
        <button className="btn btn--soft" onClick={() => setDraft({ ...EMPTY })}>
          New template
        </button>
      )}
      {error && (
        <p className="settings__error" role="alert">
          {error}
        </p>
      )}
    </section>
  );
}

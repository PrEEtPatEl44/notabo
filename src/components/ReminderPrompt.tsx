import { useEffect, useState } from "react";
import { onReminder, reminder, type ReminderMeeting } from "../lib/calendar";
import { CloseIcon, Logo } from "./icons";
import { dragHandle } from "../lib/overlay";

/** The small window shown a minute before a meeting (src-tauri/src/reminder.rs). */
export function ReminderPrompt() {
  const [meeting, setMeeting] = useState<ReminderMeeting | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    const load = () => {
      setError(null);
      reminder.current().then(setMeeting, () => setMeeting(null));
    };
    load();
    const unlisten = onReminder(load);
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      void unlisten.then((f) => f());
      clearInterval(t);
    };
  }, []);

  const join = async () => {
    setBusy(true);
    setError(null);
    try {
      await reminder.join();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const started = meeting !== null && now >= Date.parse(meeting.start);
  return (
    <div className="detected" role="dialog" aria-label="Meeting starting" {...dragHandle}>
      <Logo />
      <div className="detected__text">
        <span className="detected__when">{started ? "Started" : "Starts in a minute"}</span>
        <strong>{meeting?.title ?? "Meeting"}</strong>
        {error && <span className="detected__error" role="alert">{error}</span>}
      </div>
      <button className="btn btn--primary" onClick={join} disabled={busy}>
        {meeting?.can_join === false ? "Take notes" : "Join and take notes"}
      </button>
      <button className="iconbtn" title="Dismiss" aria-label="Dismiss" onClick={() => void reminder.dismiss()}>
        <CloseIcon />
      </button>
    </div>
  );
}

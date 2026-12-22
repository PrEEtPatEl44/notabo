import { useEffect, useState } from "react";
import { detect, onDetected, type DetectedMeeting } from "../lib/detect";
import { CloseIcon, Logo } from "./icons";
import { dragHandle } from "../lib/overlay";

/** The small always-on-top window shown when a call starts. */
export function DetectedPrompt() {
  const [meeting, setMeeting] = useState<DetectedMeeting | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const load = () => detect.current().then(setMeeting, () => setMeeting(null));
    load();
    const unlisten = onDetected(load);
    return () => {
      void unlisten.then((f) => f());
    };
  }, []);

  const take = async () => {
    setBusy(true);
    setError(null);
    try {
      await detect.takeNotes();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <div className="detected" role="dialog" aria-label="Meeting detected" {...dragHandle}>
      <Logo />
      <div className="detected__text">
        <span className="detected__when">Meeting detected</span>
        <strong>{meeting?.label ?? "A call"}</strong>
        {error && <span className="detected__error" role="alert">{error}</span>}
      </div>
      <button className="btn btn--primary" onClick={take} disabled={busy}>
        Take notes
      </button>
      <button className="iconbtn" title="Dismiss" aria-label="Dismiss" onClick={() => void detect.dismiss()}>
        <CloseIcon />
      </button>
    </div>
  );
}

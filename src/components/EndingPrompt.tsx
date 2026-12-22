import { useEffect, useState } from "react";
import { autoStop, onAutoStop } from "../lib/detect";
import { dragHandle } from "../lib/overlay";
import { recording } from "../lib/recording";

/** "Call ended · Stopping in 12 s · Keep recording", always on top. Rust
 *  owns the deadline and stops the recording; this only shows it. */
export function EndingPrompt() {
  const [message, setMessage] = useState("Stopping soon");
  const [deadline, setDeadline] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    const load = () =>
      autoStop.countdown().then((c) => {
        if (!c) return;
        setMessage(c.message);
        setDeadline(Date.now() + c.remaining_ms);
      }, () => {});
    load();
    const unlisten = onAutoStop(load);
    const tick = setInterval(() => setNow(Date.now()), 250);
    return () => {
      clearInterval(tick);
      void unlisten.then((f) => f());
    };
  }, []);

  const secs = deadline === null ? null : Math.max(0, Math.ceil((deadline - now) / 1000));
  return (
    <div className="detected" role="dialog" aria-label="Stopping soon" {...dragHandle}>
      <div className="detected__text">
        <span className="detected__kicker">{message}</span>
        <strong>{secs === null ? "Stopping soon" : `Stopping in ${secs} s`}</strong>
      </div>
      <button className="btn btn--primary" onClick={() => void autoStop.keep()}>
        Keep recording
      </button>
      <button className="btn" onClick={() => void recording.stop()}>
        Stop now
      </button>
    </div>
  );
}

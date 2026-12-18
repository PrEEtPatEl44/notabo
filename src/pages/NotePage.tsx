import { useState } from "react";

export function NotePage() {
  const [live, setLive] = useState(false);
  return (
    <div className="page">
      <h1 className="display" contentEditable suppressContentEditableWarning spellCheck={false} style={{ outline: "none", userSelect: "text" }}>
        New note
      </h1>
      <div className="note__meta">
        <span className="chip">Today</span>
        <span className="chip">Me</span>
      </div>
      <div className="notepad" contentEditable data-placeholder="Write notes…" suppressContentEditableWarning />

      <div className="bottombar">
        <button className="livepill" onClick={() => setLive((v) => !v)} aria-pressed={live}>
          <span className="bars" data-live={live}>
            <span />
            <span />
            <span />
          </span>
          {live ? "Transcribing" : "Start"}
        </button>
        <div className="askbar">Ask anything</div>
      </div>
    </div>
  );
}

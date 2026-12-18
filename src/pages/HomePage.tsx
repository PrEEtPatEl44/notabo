import { PlusIcon } from "../components/icons";

export function HomePage({
  onNewNote,
  serverConnected,
  onOpenSettings,
}: {
  onNewNote: () => void;
  serverConnected: boolean;
  onOpenSettings: () => void;
}) {
  return (
    <div className="page">
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <h1 className="display">Home</h1>
        <button className="btn btn--primary" onClick={onNewNote}>
          <PlusIcon /> New note
        </button>
      </div>

      {!serverConnected && (
        <div className="notice">
          <span>Connect your Porridge server to transcribe meetings and write notes.</span>
          <button className="btn btn--soft" onClick={onOpenSettings}>
            Open Settings
          </button>
        </div>
      )}

      <h2 className="section-label">Coming up</h2>
      <div className="empty">
        <strong>No upcoming meetings</strong>
        Connect your calendar to see meetings here and start notes in one click.
      </div>

      <h2 className="section-label">Notes</h2>
      <div className="empty">
        <strong>No notes yet</strong>
        Start a note when your next call begins. Porridge transcribes it and writes up your notes.
      </div>
    </div>
  );
}

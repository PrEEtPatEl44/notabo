export type Status = "recording" | "soon" | "upcoming" | "done" | "empty";

/** Where a meeting is: later, about to start, recording, written up, or never recorded. */
export function StatusIcon({ status }: { status: Status }) {
  return (
    <svg className="status" data-status={status} viewBox="0 0 16 16" aria-hidden>
      {status === "done" ? (
        <>
          <circle cx="8" cy="8" r="7" fill="currentColor" />
          <path d="m5 8.3 2.1 2.1L11.2 6" className="status__tick" />
        </>
      ) : (
        <>
          <circle cx="8" cy="8" r="6.2" fill="none" strokeDasharray={status === "upcoming" ? "2.4 2.47" : undefined} />
          {status === "recording" && <circle cx="8" cy="8" r="3.2" fill="currentColor" stroke="none" />}
          {status === "soon" && <path d="M8 4.6a3.4 3.4 0 0 1 0 6.8Z" fill="currentColor" stroke="none" />}
        </>
      )}
    </svg>
  );
}

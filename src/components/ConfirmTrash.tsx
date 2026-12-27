import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";

/** Asks before a note goes to the trash. */
export function ConfirmTrash({ title, live, ...on }: { title: string; live?: boolean; onConfirm: () => void; onCancel: () => void }) {
  return (
    <Confirm title={`Move “${title || "Untitled"}” to trash?`} action="Move to trash" {...on}>
      {live ? "Recording stops. " : ""}You can restore it in Settings.
    </Confirm>
  );
}

export function Confirm({
  title,
  action,
  children,
  onConfirm,
  onCancel,
}: {
  title: string;
  action: string;
  children: ReactNode;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    ref.current?.focus();
    return () => before?.focus();
  }, []);
  // Outside the page: headers can be dragged to move the window.
  return createPortal(
    <div
      className="cmdk-back"
      onMouseDown={(e) => e.target === e.currentTarget && onCancel()}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onCancel();
        if (e.key !== "Tab") return;
        // Two buttons: Tab goes between them and stays here.
        e.preventDefault();
        const [a, b] = e.currentTarget.querySelectorAll("button");
        (document.activeElement === a ? b : a).focus();
      }}
    >
      <div className="confirm" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" aria-describedby="confirm-text">
        <h2 id="confirm-title">{title}</h2>
        <p id="confirm-text">{children}</p>
        <div className="confirm__buttons">
          <button className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button ref={ref} className="btn btn--primary" onClick={onConfirm}>
            {action}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

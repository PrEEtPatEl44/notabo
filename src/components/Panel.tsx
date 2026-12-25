import type { ReactNode } from "react";

/** The content panel: a header, an optional row of tabs, and what scrolls. */
export function Panel({
  crumb,
  title,
  actions,
  tabs,
  footer,
  children,
}: {
  /** Where this page sits, such as a way back to Home. */
  crumb?: ReactNode;
  title: ReactNode;
  actions?: ReactNode;
  /** As wide as the page under it. */
  tabs?: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
}) {
  return (
    <>
      <header className="head" data-tauri-drag-region="deep">
        {crumb}
        {title}
        <span className="spacer" />
        {actions}
      </header>
      {tabs && (
        <div className="tabs">
          <div className="tabs__in">{tabs}</div>
        </div>
      )}
      <div className="scroll">{children}</div>
      {footer}
    </>
  );
}

import { useEffect, useState } from "react";
import { detect, type CallApp } from "./detect";

const icons = new Map<CallApp, Promise<string | null>>();
/** The call app's own logo, asked for once. */
export function useAppIcon(app: CallApp | null | undefined) {
  const [icon, setIcon] = useState<string | null>(null);
  useEffect(() => {
    setIcon(null);
    if (!app) return;
    let current = true;
    const asked = icons.get(app) ?? detect.icon(app).catch(() => null);
    icons.set(app, asked);
    void asked.then((i) => {
      // Offline, say: ask again next time.
      if (!i) icons.delete(app);
      if (current) setIcon(i);
    });
    return () => {
      current = false;
    };
  }, [app]);
  return icon;
}

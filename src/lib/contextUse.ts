// Context occupancy of each Claude Code session (measured from its documented status line), for
// the "context nearly full" mark in the session list.
import { create } from "zustand";
import { api } from "./api";

export const CONTEXT_WARN_SETTING = "usage.contextWarnPercent";

/** Share of the context at which a session is marked (default 80; 0 = off). */
export function contextLimit(settings: Record<string, unknown>): number | null {
  const v = Number(settings[CONTEXT_WARN_SETTING] ?? 80);
  return v >= 1 && v <= 100 ? v : null;
}

export const useContextUse = create<{ pct: Record<string, number> }>(() => ({ pct: {} }));

let pending: number | null = null;

/** Re-read the latest context occupancy; bursts of status line samples are read once. */
export function refreshContextUse(delayMs = 1500): void {
  if (pending != null) return;
  pending = window.setTimeout(() => {
    pending = null;
    api.usageReport(1).then(
      (r) =>
        useContextUse.setState({
          pct: Object.fromEntries(r.sessions.filter((s) => s.ctxUsedPct != null).map((s) => [s.sessionId, s.ctxUsedPct as number])),
        }),
      () => {},
    );
  }, delayMs);
}

// Agent sessions running on this computer outside DevCorePilot, whatever started them (TD-033):
// Claude from its documented `claude agents --json`, the other agents from the process list.
// Refreshed every 20 s while the app runs; only process facts and documented statuses are shown.
import { create } from "zustand";
import { api, isTauri } from "./api";
import type { ExternalSession } from "./types";

export const EXTERNAL_EVERY = 20_000;

export const useExternal = create<{
  running: ExternalSession[];
  /** Set when the sidebar asks the history page to unfold its "outside" section. */
  focus: boolean;
}>(() => ({ running: [], focus: false }));

let inflight = false;

export async function refreshExternal(): Promise<void> {
  if (!isTauri || inflight) return;
  inflight = true;
  try {
    const r = await api.externalRunning();
    useExternal.setState({ running: r.sessions.filter((s) => s.active) });
  } catch {
    // Listing is best effort: keep the last result.
  } finally {
    inflight = false;
  }
}

/** Display name: the conversation's title, else its folder's name. */
export function externalLabel(s: ExternalSession): string {
  if (s.title) return s.title;
  if (s.firstPrompt) return s.firstPrompt;
  if (s.cwd) return s.cwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || s.cwd;
  return s.providerSessionId ? `${s.providerSessionId.slice(0, 8)}…` : "—";
}

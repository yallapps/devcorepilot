// Subagents running for each session (documented Claude Code SubagentStart / SubagentStop hooks).
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api } from "./api";

export const useSubagents = create<{ agents: Record<string, string[]> }>(() => ({ agents: {} }));

export function setSubagents(id: string, agents: string[]): void {
  useSubagents.setState((s) => {
    const next = { ...s.agents };
    if (agents.length > 0) next[id] = agents;
    else delete next[id];
    return { agents: next };
  });
}

/** Current state, then every change pushed by the session manager. */
export function watchSubagents(): () => void {
  void api.sessionsSubagents().then((all) => useSubagents.setState({ agents: all }), () => {});
  const un = listen<{ id: string; agents: string[] }>("session-subagents", (e) => setSubagents(e.payload.id, e.payload.agents));
  return () => void un.then((f) => f());
}

/** "Explore ×2, Plan" */
export function subagentSummary(agents: string[]): string {
  const counts = new Map<string, number>();
  for (const a of agents) counts.set(a, (counts.get(a) ?? 0) + 1);
  return [...counts].map(([k, n]) => (n > 1 ? `${k} ×${n}` : k)).join(", ");
}

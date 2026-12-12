// Display mode (redesign, point 2): "claude" shows Claude Code only — sessions, new session, tabs,
// palette, history — so it is never mixed up with the other agents; "all" is the multi-agent view.
import type { Project, Session } from "./types";
import { useApp } from "../stores/app";
import { selectSessionsSorted } from "../stores/app";

export type Mode = "claude" | "all";
export const MODE_SETTING = "ui.mode";

export const modeOf = (settings: Record<string, unknown>): Mode => (settings[MODE_SETTING] === "claude" ? "claude" : "all");

export function useMode(): [Mode, (m: Mode) => void] {
  const settings = useApp((s) => s.settings);
  const setSetting = useApp((s) => s.setSetting);
  return [modeOf(settings), (m) => void setSetting(MODE_SETTING, m)];
}

export const inMode = (s: Pick<Session, "provider">, mode: Mode) => mode === "all" || s.provider === "claude-code";

/**
 * Running sessions shown in the sidebar and the workspace tabs, in one order: grouped by project
 * (projects in their usual order), the usual session order inside each group. Numbers (Alt+1…9)
 * follow this order.
 */
export function runningInOrder(sessions: Record<string, Session>, projects: Project[], mode: Mode): Session[] {
  const order = new Map(projects.map((p, i) => [p.id, i]));
  const rank = (s: Session) => order.get(s.projectId ?? "") ?? Number.MAX_SAFE_INTEGER;
  return selectSessionsSorted(sessions)
    .filter((s) => s.live && inMode(s, mode))
    .map((s, i) => ({ s, i }))
    .sort((a, b) => rank(a.s) - rank(b.s) || a.i - b.i)
    .map((x) => x.s);
}

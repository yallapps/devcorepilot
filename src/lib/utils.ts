import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { tr, dateLocale } from "../i18n";
import type { AgentId, ProviderId, Session, SessionColor, SessionStatus } from "./types";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** Session / group colors (readable on dark and light themes). */
export const SESSION_COLORS: Record<SessionColor, string> = {
  red: "#ef4444",
  orange: "#f97316",
  amber: "#f59e0b",
  green: "#22c55e",
  teal: "#14b8a6",
  blue: "#3b82f6",
  violet: "#8b5cf6",
  pink: "#ec4899",
};

export function relativeTime(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return "—";
  const t = new Date(iso).getTime();
  if (Number.isNaN(t)) return "—";
  const s = Math.round((now - t) / 1000);
  if (s < 5) return tr("time.justNow");
  if (s < 60) return tr("time.secondsAgo", { n: s });
  const m = Math.round(s / 60);
  if (m < 60) return tr("time.minutesAgo", { n: m });
  const h = Math.round(m / 60);
  if (h < 24) return tr("time.hoursAgo", { n: h });
  const d = Math.round(h / 24);
  if (d < 30) return tr("time.daysAgo", { n: d });
  return new Date(iso).toLocaleDateString(dateLocale());
}

export function formatDuration(totalSecs: number): string {
  const s = Math.max(0, Math.round(totalSecs));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

export const providerMeta: Record<ProviderId, { label: string; short: string; color: string }> = {
  "claude-code": { label: "Claude Code", short: "Claude", color: "var(--claude)" },
  codex: { label: "Codex", short: "Codex", color: "var(--codex)" },
  gemini: { label: "Gemini CLI", short: "Gemini", color: "var(--gemini)" },
  opencode: { label: "OpenCode", short: "OpenCode", color: "var(--opencode)" },
  shell: {
    get label() {
      return tr("provider.terminal");
    },
    get short() {
      return tr("provider.terminal");
    },
    color: "var(--fg-muted)",
  },
};

/** Every coding agent DevCorePilot supports, in display order (terminals are not agents). */
export const AGENTS: AgentId[] = ["claude-code", "codex", "gemini", "opencode"];

/** Status colors; `label` is translated in the current interface language when read. */
function status(key: SessionStatus, color: string, pulse?: boolean) {
  return {
    get label() {
      return tr(`status.${key}`);
    },
    color,
    pulse,
  };
}

export const statusMeta: Record<SessionStatus, { label: string; color: string; pulse?: boolean }> = {
  starting: status("starting", "var(--info)", true),
  working: status("working", "var(--accent)", true),
  waiting_for_input: status("waiting_for_input", "var(--warning)", true),
  ready: status("ready", "var(--success)"),
  stopped: status("stopped", "var(--fg-subtle)"),
  failed: status("failed", "var(--danger)"),
  unknown: status("unknown", "var(--fg-muted)"),
};

/** What can be done with a session that is not live in this instance. */
export function sessionLifecycle(s: Session): "live" | "orphaned" | "resumable" | "historical" {
  if (s.live) return "live";
  if (s.pid != null && !s.endedAt) return "orphaned";
  // A terminal can always be reopened (a new shell in the same folder).
  if (s.providerSessionId || s.provider === "shell") return "resumable";
  return "historical";
}

export function basename(p: string): string {
  const parts = p.replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || p;
}

export function samePath(a: string, b: string): boolean {
  const n = (s: string) => s.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return n(a) === n(b);
}

/** Replace `{{variable}}` placeholders. Unknown variables are left untouched. */
export function fillTemplate(body: string, vars: Record<string, string>): string {
  return body.replace(/\{\{\s*([\w.-]+)\s*\}\}/g, (m, k: string) => (k in vars ? vars[k] : m));
}

export function templateVariables(body: string): string[] {
  const out = new Set<string>();
  for (const m of body.matchAll(/\{\{\s*([\w.-]+)\s*\}\}/g)) out.add(m[1]);
  return [...out];
}

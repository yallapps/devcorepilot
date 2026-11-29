import type { ProviderId, Session } from "../lib/types";
import { cn, providerMeta, sessionLifecycle, statusMeta } from "../lib/utils";
import { Tooltip } from "./ui";

const providerMark: Record<ProviderId, string> = { "claude-code": "C", codex: "X", gemini: "G", opencode: "O", shell: "$" };

export function ProviderMark({ provider, size = 18 }: { provider: ProviderId; size?: number }) {
  const m = providerMeta[provider];
  return (
    <span
      aria-label={m.label}
      className="inline-flex shrink-0 items-center justify-center rounded-[5px] font-semibold leading-none"
      style={{
        width: size,
        height: size,
        fontSize: Math.round(size * 0.55),
        color: m.color,
        background: `color-mix(in srgb, ${m.color} 16%, transparent)`,
        boxShadow: `inset 0 0 0 1px color-mix(in srgb, ${m.color} 30%, transparent)`,
      }}
    >
      {providerMark[provider]}
    </span>
  );
}

export function ProviderLabel({ provider }: { provider: ProviderId }) {
  return (
    <span className="inline-flex items-center gap-1.5 text-xs text-fg-muted">
      <ProviderMark provider={provider} size={16} />
      {providerMeta[provider].label}
    </span>
  );
}

export function StatusDot({ session, className }: { session: Session; className?: string }) {
  const lc = sessionLifecycle(session);
  const m = statusMeta[session.status];
  const live = lc === "live";
  return (
    <span
      className={cn("inline-block size-2 shrink-0 rounded-full", live && m.pulse && "animate-pulse-dot", className)}
      style={{ background: live || session.status === "failed" ? m.color : "var(--fg-subtle)" }}
    />
  );
}

export function StatusBadge({ session }: { session: Session }) {
  const lc = sessionLifecycle(session);
  let label = statusMeta[session.status].label;
  let color = statusMeta[session.status].color;
  if (lc === "orphaned") {
    label = "Orphaned";
    color = "var(--warning)";
  } else if (!session.live && session.status !== "failed") {
    label = lc === "resumable" ? "Resumable" : "Ended";
    color = "var(--fg-subtle)";
  }
  const estimated = session.live && session.statusConfidence === "estimated";
  const tip = estimated
    ? "Estimated: this provider has not reported a documented status event yet. DevCorePilot never guesses from terminal text."
    : lc === "orphaned"
      ? "A process from a previous run may still be alive. It cannot be re-attached; you can terminate it."
      : lc === "resumable"
        ? "The process has stopped. The conversation can be resumed through the provider's official resume command."
        : lc === "historical"
          ? "No provider session id is known; this session can only be inspected."
          : "Reported by a documented provider event.";
  return (
    <Tooltip label={tip}>
      <span
        className="inline-flex h-5 shrink-0 items-center gap-1.5 whitespace-nowrap rounded px-1.5 text-[11px] font-medium"
        style={{ color, background: `color-mix(in srgb, ${color} 13%, transparent)` }}
      >
        <StatusDot session={session} />
        {label}
        {estimated && <span className="opacity-70">· est.</span>}
      </span>
    </Tooltip>
  );
}

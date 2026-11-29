import { Gauge, PauseCircle } from "lucide-react";
import type { QuotaWindow } from "../lib/types";
import { cn } from "../lib/utils";
import { useApp } from "../stores/app";
import { Tooltip } from "./ui";

/** Reset time: "15:40" today, otherwise "Mon 09:00". */
export function formatReset(epochSecs: number, now = Date.now()): string {
  const d = new Date(epochSecs * 1000);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return d.getTime() - now < 20 * 3600 * 1000 ? time : `${d.toLocaleDateString([], { weekday: "short" })} ${time}`;
}

function tone(pct: number, ceiling: number | null) {
  if (pct >= (ceiling ?? 90)) return "bg-danger";
  if (pct >= 70) return "bg-warning";
  return "bg-accent";
}

function Row({ label, w, ceiling }: { label: string; w: QuotaWindow; ceiling: number | null }) {
  const pct = Math.max(0, Math.min(100, w.usedPercentage));
  return (
    <div className="flex items-center gap-2 text-[11px]">
      <span className="w-5 shrink-0 text-fg-subtle">{label}</span>
      <div className="relative h-1.5 flex-1 overflow-hidden rounded-full bg-border" role="meter" aria-label={`${label} quota`} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div className={cn("h-full rounded-full", tone(pct, ceiling))} style={{ width: `${pct}%` }} />
        {ceiling != null && <div className="absolute top-0 h-full w-px bg-fg-muted" style={{ left: `${ceiling}%` }} />}
      </div>
      <span className="w-8 shrink-0 text-right tabular-nums">{Math.round(pct)}%</span>
      <span className="w-[68px] shrink-0 truncate text-right text-fg-subtle">{formatReset(w.resetsAt)}</span>
    </div>
  );
}

/**
 * Always-visible provider quota (Claude Code 5-hour and 7-day windows), as reported by the
 * provider's documented status line data. Nothing is shown as a quota unless it was measured.
 */
export function QuotaBar({ collapsed }: { collapsed: boolean }) {
  const quota = useApp((s) => s.quota);
  const windows = quota ? ([["5h", quota.fiveHour], ["7d", quota.sevenDay]] as const).filter(([, w]) => w) : [];
  const sampled = quota?.sampledAt ? new Date(quota.sampledAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : null;
  const tip = windows.length
    ? `Claude Code usage windows, measured from its status line (last report ${sampled}). Resets shown in local time.${quota?.ceiling ? ` Queued prompts pause at ${quota.ceiling}%.` : ""}`
    : "No quota reported yet. Claude Code reports its 5-hour and 7-day windows for subscription accounts, after the first response of a session launched by DevCorePilot.";

  if (collapsed) {
    const max = windows.reduce((m, [, w]) => Math.max(m, w!.usedPercentage), 0);
    return (
      <Tooltip label={<span className="block max-w-64">{tip}</span>} side="right">
        <div className="flex h-8 items-center justify-center text-[10px] tabular-nums text-fg-muted">
          {quota?.paused ? <PauseCircle className="size-4 text-danger" /> : windows.length ? `${Math.round(max)}%` : <Gauge className="size-4 text-fg-subtle" />}
        </div>
      </Tooltip>
    );
  }
  return (
    <Tooltip label={<span className="block max-w-64">{tip}</span>} side="right">
      <div className="space-y-1 rounded-md px-2 py-1.5" data-testid="quota-bar">
        {windows.length ? (
          windows.map(([label, w]) => <Row key={label} label={label} w={w!} ceiling={quota?.ceiling ?? null} />)
        ) : (
          <div className="flex items-center gap-1.5 text-[11px] text-fg-subtle">
            <Gauge className="size-3.5" /> Quota: no data yet
          </div>
        )}
        {quota?.paused && (
          <div className="flex items-center gap-1 text-[11px] text-danger">
            <PauseCircle className="size-3" /> Queue paused at {quota.ceiling}%
          </div>
        )}
      </div>
    </Tooltip>
  );
}

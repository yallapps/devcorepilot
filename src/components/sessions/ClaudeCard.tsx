import { useEffect, useState } from "react";
import { useT } from "../../i18n";
import { api, onUsageUpdated } from "../../lib/api";
import type { QuotaWindow, Session, SessionUsage } from "../../lib/types";
import { useApp } from "../../stores/app";
import { formatReset } from "../QuotaBar";
import { SectionTitle } from "../ui";

function Bar({ label, pct, right }: { label: string; pct: number; right: string }) {
  const p = Math.max(0, Math.min(100, pct));
  return (
    <div className="space-y-1">
      <div className="flex items-baseline justify-between text-[11px]">
        <span className="text-fg-muted">{label}</span>
        <span className="tabular-nums text-fg-subtle">
          <span className="text-fg">{Math.round(p)}%</span> · {right}
        </span>
      </div>
      <div className="h-1 overflow-hidden rounded-full bg-border" role="meter" aria-label={label} aria-valuenow={Math.round(p)} aria-valuemin={0} aria-valuemax={100}>
        <div className={p >= 90 ? "h-full rounded-full bg-danger" : "h-full rounded-full bg-accent shadow-glow"} style={{ width: `${p}%` }} />
      </div>
    </div>
  );
}

/**
 * Claude Code session panel (redesign, Claude mode): quota windows and context are measured from
 * Claude's documented status line data (TD-017); the cost is DevCorePilot's estimate and says so.
 */
export function ClaudeCard({ session }: { session: Session }) {
  const t = useT();
  const quota = useApp((s) => s.quota);
  const [usage, setUsage] = useState<SessionUsage | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () =>
      api.usageReport(30).then(
        (r) => alive && setUsage(r.sessions.find((x) => x.sessionId === session.id) ?? null),
        () => {},
      );
    void load();
    const un = onUsageUpdated(() => void load());
    return () => {
      alive = false;
      void un.then((f) => f());
    };
  }, [session.id]);

  const w = (q: QuotaWindow | null | undefined, label: string) => q && <Bar label={label} pct={q.usedPercentage} right={t("layout.claude.reset", { at: formatReset(q.resetsAt) })} />;
  const hasAny = quota?.fiveHour || quota?.sevenDay || usage;
  return (
    <div>
      <SectionTitle>Claude</SectionTitle>
      <div className="space-y-2.5 rounded-lg border border-accent/30 bg-accent-soft/40 p-3">
        {w(quota?.fiveHour, t("layout.claude.fiveHour"))}
        {w(quota?.sevenDay, t("layout.claude.sevenDay"))}
        {usage?.ctxUsedPct != null && (
          <Bar label={t("layout.claude.context")} pct={usage.ctxUsedPct} right={usage.ctxSize ? t("layout.claude.tokens", { n: Math.round(usage.ctxSize / 1000) }) : t("layout.claude.measured")} />
        )}
        {usage && (
          <div className="flex justify-between text-[11px]">
            <span className="text-fg-muted">{usage.model ?? "—"}</span>
            <span className="tabular-nums text-fg-subtle">
              ≈ ${usage.costUsd.toFixed(2)} · {t("layout.claude.estimated")}
            </span>
          </div>
        )}
        {!hasAny && <div className="text-[11px] text-fg-subtle">{t("layout.claude.noData")}</div>}
        <div className="text-[10px] text-fg-subtle">
          {session.statusConfidence === "measured" ? t("layout.claude.statusMeasured") : t("layout.claude.statusEstimated")}
        </div>
      </div>
    </div>
  );
}

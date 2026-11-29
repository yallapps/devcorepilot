import { Info } from "lucide-react";
import { useEffect, useState } from "react";
import { Card, EmptyState, PageHeader, SectionTitle, Select, Spinner } from "../components/ui";
import { useT } from "../i18n";
import { api, errorMessage, onUsageUpdated } from "../lib/api";
import type { CostBucket, ProviderId, UsageReport, UsageSummary } from "../lib/types";
import { AGENTS, formatDuration, providerMeta } from "../lib/utils";

function Metric({ label, value, note }: { label: string; value: string; note: string }) {
  return (
    <Card className="px-4 py-3">
      <div className="text-[11px] text-fg-subtle">{label}</div>
      <div className="mt-1 text-2xl font-semibold tabular-nums tracking-tight">{value}</div>
      <div className="text-[10px] uppercase tracking-wider text-success">{note}</div>
    </Card>
  );
}

export function AnalyticsPage() {
  const t = useT();
  const [days, setDays] = useState(30);
  const [data, setData] = useState<UsageSummary | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setData(null);
    api.usageSummary(days).then(setData, (e) => setError(errorMessage(e)));
  }, [days]);

  const dayKeys = data ? [...new Set(data.byDay.map((d) => d.day))] : [];
  const maxDay = data ? Math.max(1, ...dayKeys.map((k) => data.byDay.filter((d) => d.day === k).reduce((a, b) => a + b.sessions, 0))) : 1;

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader
        title={t("pages.analytics.title")}
        subtitle={t("pages.analytics.subtitle")}
        actions={
          <Select className="w-36" value={days} onChange={(e) => setDays(Number(e.target.value))} aria-label={t("pages.analytics.period")}>
            <option value={7}>{t("pages.analytics.last7")}</option>
            <option value={30}>{t("pages.analytics.last30")}</option>
            <option value={90}>{t("pages.analytics.last90")}</option>
            <option value={365}>{t("pages.analytics.lastYear")}</option>
          </Select>
        }
      />
      <div className="space-y-6 px-8 py-6">
        <div className="flex items-start gap-2 rounded-md border border-border bg-panel p-3 text-xs text-fg-muted">
          <Info className="mt-0.5 size-3.5 shrink-0 text-info" />
          <span>
            {t("pages.analytics.infoA")}<b className="text-fg">{t("pages.analytics.infoBold")}</b>{t("pages.analytics.infoB")}
          </span>
        </div>
        {error && <div className="text-xs text-danger">{error}</div>}
        {!data ? (
          !error && <div className="flex justify-center py-10"><Spinner /></div>
        ) : data.totalSessions === 0 ? (
          <Card><EmptyState title={t("pages.analytics.noSessions")} /></Card>
        ) : (
          <>
            <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
              <Metric label={t("pages.analytics.sessions")} value={String(data.totalSessions)} note={t("status.measured")} />
              <Metric label={t("pages.analytics.runTime")} value={formatDuration(data.totalDurationSecs)} note={t("status.measured")} />
              <Metric label={t("pages.analytics.runningNow")} value={String(data.runningSessions)} note={t("status.measured")} />
              <Metric label={t("pages.analytics.failedSessions")} value={String(data.byProvider.reduce((a, b) => a + b.failed, 0))} note={t("status.measured")} />
            </div>

            <section>
              <SectionTitle>{t("pages.analytics.perDay")}</SectionTitle>
              <Card className="p-4">
                <div className="flex h-40 items-end gap-1">
                  {dayKeys.map((k) => {
                    const rows = data.byDay.filter((d) => d.day === k);
                    return (
                      <div key={k} className="group relative flex h-full flex-1 flex-col justify-end" title={`${k}: ${rows.map((r) => `${providerMeta[r.provider as ProviderId]?.short ?? r.provider} ${r.sessions}`).join(", ")}`}>
                        {rows.map((r) => (
                          <div key={r.provider} style={{ height: `${(r.sessions / maxDay) * 100}%`, background: providerMeta[r.provider as ProviderId]?.color ?? "var(--fg-subtle)" }} className="w-full min-h-[2px] first:rounded-t-sm" />
                        ))}
                      </div>
                    );
                  })}
                </div>
                <div className="mt-2 flex justify-between text-[10px] text-fg-subtle">
                  <span>{dayKeys[0]}</span>
                  <span>{dayKeys[dayKeys.length - 1]}</span>
                </div>
                <div className="mt-3 flex gap-4 text-[11px] text-fg-muted">
                  {AGENTS.map((p) => (
                    <span key={p} className="flex items-center gap-1.5"><span className="size-2 rounded-sm" style={{ background: providerMeta[p].color }} />{providerMeta[p].label}</span>
                  ))}
                </div>
              </Card>
            </section>

            <div className="grid gap-6 lg:grid-cols-2">
              <section>
                <SectionTitle>{t("pages.analytics.byAgent")}</SectionTitle>
                <Card className="overflow-hidden">
                  {data.byProvider.map((p) => (
                    <div key={p.provider} className="grid grid-cols-4 gap-2 border-b border-border px-4 py-2.5 text-xs last:border-b-0">
                      <span className="font-medium">{providerMeta[p.provider as ProviderId]?.label ?? p.provider}</span>
                      <span className="text-fg-muted">{t("pages.analytics.nSessions", { n: p.sessions })}</span>
                      <span className="text-fg-muted">{formatDuration(p.durationSecs)}</span>
                      <span className={p.failed ? "text-danger" : "text-fg-subtle"}>{t("pages.analytics.nFailed", { n: p.failed })}</span>
                    </div>
                  ))}
                </Card>
              </section>
              <section>
                <SectionTitle>{t("pages.analytics.byProject")}</SectionTitle>
                <Card className="overflow-hidden">
                  {data.byProject.map((p) => (
                    <div key={p.projectId ?? "none"} className="grid grid-cols-3 gap-2 border-b border-border px-4 py-2.5 text-xs last:border-b-0">
                      <span className="truncate font-medium">{p.projectName ?? t("pages.analytics.noProject")}</span>
                      <span className="text-fg-muted">{t("pages.analytics.nSessions", { n: p.sessions })}</span>
                      <span className="text-fg-muted">{formatDuration(p.durationSecs)}</span>
                    </div>
                  ))}
                </Card>
              </section>
            </div>
          </>
        )}
        <ConsumptionSection days={days} />
      </div>
    </div>
  );
}

const usd = (n: number) => `$${n < 1 ? n.toFixed(3) : n.toFixed(2)}`;

function Buckets({ title, rows }: { title: string; rows: CostBucket[] }) {
  const t = useT();
  const max = Math.max(1e-9, ...rows.map((r) => r.costUsd));
  return (
    <section>
      <SectionTitle>{title}</SectionTitle>
      <Card className="overflow-hidden">
        {rows.length === 0 && <div className="px-4 py-3 text-xs text-fg-subtle">{t("pages.analytics.noData")}</div>}
        {rows.map((r) => (
          <div key={r.key || "none"} className="grid grid-cols-[minmax(0,1fr)_120px_64px] items-center gap-3 border-b border-border px-4 py-2 text-xs last:border-b-0">
            <span className="truncate font-medium">{r.label}</span>
            <div className="h-1.5 overflow-hidden rounded-full bg-border"><div className="h-full rounded-full bg-accent" style={{ width: `${(r.costUsd / max) * 100}%` }} /></div>
            <span className="text-right tabular-nums text-fg-muted">{usd(r.costUsd)}</span>
          </div>
        ))}
      </Card>
    </section>
  );
}

/** Consumption from Claude Code's documented status line data. Cost is a client estimate. */
function ConsumptionSection({ days }: { days: number }) {
  const t = useT();
  const [rep, setRep] = useState<UsageReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () => api.usageReport(days).then((r) => alive && setRep(r), (e) => alive && setError(errorMessage(e)));
    void load();
    const un = onUsageUpdated(() => void load());
    return () => {
      alive = false;
      void un.then((f) => f());
    };
  }, [days]);
  return (
    <div className="space-y-6 border-t border-border pt-6">
      <div>
        <h2 className="text-[15px] font-semibold">{t("pages.analytics.consumption")}</h2>
        <p className="mt-1 text-xs text-fg-muted">
          {t("pages.analytics.consA")}<b className="text-fg">{t("pages.analytics.consBold")}</b>{t("pages.analytics.consB")}
        </p>
      </div>
      {error && <div className="text-xs text-danger">{error}</div>}
      {!rep ? (
        !error && <div className="flex justify-center py-6"><Spinner /></div>
      ) : (
        <>
          <div className="grid grid-cols-2 gap-3 lg:grid-cols-3">
            <Metric label={t("pages.analytics.estCost")} value={usd(rep.totalCostUsd)} note={t("pages.analytics.measuredEstimate")} />
            <Metric label={t("pages.analytics.withUsage")} value={String(rep.sessions.length)} note={t("status.measured")} />
            <Metric label={t("pages.analytics.withoutData")} value={String(rep.sessionsWithoutData)} note={t("status.measured")} />
          </div>
          <Buckets title={t("pages.analytics.costPerDay")} rows={rep.byDay} />
          <div className="grid gap-6 lg:grid-cols-2">
            <Buckets title={t("pages.analytics.byProject")} rows={rep.byProject} />
            <Buckets title={t("pages.analytics.byModel")} rows={rep.byModel} />
          </div>
          <section>
            <SectionTitle>{t("pages.analytics.bySession")}</SectionTitle>
            <Card className="overflow-hidden">
              {rep.sessions.length === 0 && <div className="px-4 py-3 text-xs text-fg-subtle">{t("pages.analytics.noUsage")}</div>}
              {rep.sessions.map((s) => (
                <div key={s.sessionId} className="grid grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)_minmax(0,1fr)_110px_64px] items-center gap-3 border-b border-border px-4 py-2 text-xs last:border-b-0">
                  <span className="truncate font-medium">{s.name}</span>
                  <span className="truncate text-fg-muted">{s.projectName ?? t("pages.analytics.noProject")}</span>
                  <span className="truncate text-fg-muted">{s.model ?? t("pages.analytics.unknownModel")}</span>
                  <span className="text-right tabular-nums text-fg-muted" title={t("pages.analytics.ctxTitle")}>
                    {s.ctxUsedPct != null ? `ctx ${Math.round(s.ctxUsedPct)}%` : "ctx —"}
                    {s.ctxInputTokens != null && s.ctxSize ? ` · ${Math.round(s.ctxInputTokens / 1000)}k/${Math.round(s.ctxSize / 1000)}k` : ""}
                  </span>
                  <span className="text-right tabular-nums">{usd(s.costUsd)}</span>
                </div>
              ))}
            </Card>
          </section>
        </>
      )}
    </div>
  );
}

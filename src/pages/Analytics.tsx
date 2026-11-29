import { Info } from "lucide-react";
import { useEffect, useState } from "react";
import { Card, EmptyState, PageHeader, SectionTitle, Select, Spinner } from "../components/ui";
import { api, errorMessage, onUsageUpdated } from "../lib/api";
import type { CostBucket, ProviderId, UsageReport, UsageSummary } from "../lib/types";
import { formatDuration, providerMeta } from "../lib/utils";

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
        title="Usage Analytics"
        subtitle="Computed locally from sessions DevCorePilot launched."
        actions={
          <Select className="w-36" value={days} onChange={(e) => setDays(Number(e.target.value))} aria-label="Period">
            <option value={7}>Last 7 days</option>
            <option value={30}>Last 30 days</option>
            <option value={90}>Last 90 days</option>
            <option value={365}>Last year</option>
          </Select>
        }
      />
      <div className="space-y-6 px-8 py-6">
        <div className="flex items-start gap-2 rounded-md border border-border bg-panel p-3 text-xs text-fg-muted">
          <Info className="mt-0.5 size-3.5 shrink-0 text-info" />
          <span>
            Session figures are <b className="text-fg">measured</b> from process start and exit times. Consumption (further down) comes only
            from data the provider documents; DevCorePilot never estimates tokens or costs from guesses.
          </span>
        </div>
        {error && <div className="text-xs text-danger">{error}</div>}
        {!data ? (
          !error && <div className="flex justify-center py-10"><Spinner /></div>
        ) : data.totalSessions === 0 ? (
          <Card><EmptyState title="No sessions in this period" /></Card>
        ) : (
          <>
            <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
              <Metric label="Sessions" value={String(data.totalSessions)} note="measured" />
              <Metric label="Agent run time" value={formatDuration(data.totalDurationSecs)} note="measured" />
              <Metric label="Running now" value={String(data.runningSessions)} note="measured" />
              <Metric label="Failed sessions" value={String(data.byProvider.reduce((a, b) => a + b.failed, 0))} note="measured" />
            </div>

            <section>
              <SectionTitle>Sessions per day</SectionTitle>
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
                  {(["claude-code", "codex"] as ProviderId[]).map((p) => (
                    <span key={p} className="flex items-center gap-1.5"><span className="size-2 rounded-sm" style={{ background: providerMeta[p].color }} />{providerMeta[p].label}</span>
                  ))}
                </div>
              </Card>
            </section>

            <div className="grid gap-6 lg:grid-cols-2">
              <section>
                <SectionTitle>By agent</SectionTitle>
                <Card className="overflow-hidden">
                  {data.byProvider.map((p) => (
                    <div key={p.provider} className="grid grid-cols-4 gap-2 border-b border-border px-4 py-2.5 text-xs last:border-b-0">
                      <span className="font-medium">{providerMeta[p.provider as ProviderId]?.label ?? p.provider}</span>
                      <span className="text-fg-muted">{p.sessions} sessions</span>
                      <span className="text-fg-muted">{formatDuration(p.durationSecs)}</span>
                      <span className={p.failed ? "text-danger" : "text-fg-subtle"}>{p.failed} failed</span>
                    </div>
                  ))}
                </Card>
              </section>
              <section>
                <SectionTitle>By project</SectionTitle>
                <Card className="overflow-hidden">
                  {data.byProject.map((p) => (
                    <div key={p.projectId ?? "none"} className="grid grid-cols-3 gap-2 border-b border-border px-4 py-2.5 text-xs last:border-b-0">
                      <span className="truncate font-medium">{p.projectName ?? "No project"}</span>
                      <span className="text-fg-muted">{p.sessions} sessions</span>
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
  const max = Math.max(1e-9, ...rows.map((r) => r.costUsd));
  return (
    <section>
      <SectionTitle>{title}</SectionTitle>
      <Card className="overflow-hidden">
        {rows.length === 0 && <div className="px-4 py-3 text-xs text-fg-subtle">No data.</div>}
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
        <h2 className="text-[15px] font-semibold">Consumption</h2>
        <p className="mt-1 text-xs text-fg-muted">
          From the status line data Claude Code documents for each session launched by DevCorePilot. <b className="text-fg">Cost is a client-side
          estimate at list price</b> computed by Claude Code, not your bill (subscriptions are not billed per token). Context figures describe
          the current context window, not cumulative tokens. Codex does not expose usage through a documented interface DevCorePilot uses: its
          sessions are counted as “without data”.
        </p>
      </div>
      {error && <div className="text-xs text-danger">{error}</div>}
      {!rep ? (
        !error && <div className="flex justify-center py-6"><Spinner /></div>
      ) : (
        <>
          <div className="grid grid-cols-2 gap-3 lg:grid-cols-3">
            <Metric label="Estimated cost (client estimate)" value={usd(rep.totalCostUsd)} note="measured · estimate" />
            <Metric label="Sessions with usage data" value={String(rep.sessions.length)} note="measured" />
            <Metric label="Sessions without data" value={String(rep.sessionsWithoutData)} note="measured" />
          </div>
          <Buckets title="Estimated cost per day" rows={rep.byDay} />
          <div className="grid gap-6 lg:grid-cols-2">
            <Buckets title="By project" rows={rep.byProject} />
            <Buckets title="By model" rows={rep.byModel} />
          </div>
          <section>
            <SectionTitle>By session</SectionTitle>
            <Card className="overflow-hidden">
              {rep.sessions.length === 0 && <div className="px-4 py-3 text-xs text-fg-subtle">No session reported usage in this period.</div>}
              {rep.sessions.map((s) => (
                <div key={s.sessionId} className="grid grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)_minmax(0,1fr)_110px_64px] items-center gap-3 border-b border-border px-4 py-2 text-xs last:border-b-0">
                  <span className="truncate font-medium">{s.name}</span>
                  <span className="truncate text-fg-muted">{s.projectName ?? "No project"}</span>
                  <span className="truncate text-fg-muted">{s.model ?? "unknown model"}</span>
                  <span className="text-right tabular-nums text-fg-muted" title="Current context window occupancy">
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

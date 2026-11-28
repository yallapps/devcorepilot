import { Info } from "lucide-react";
import { useEffect, useState } from "react";
import { Card, EmptyState, PageHeader, SectionTitle, Select, Spinner } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import type { ProviderId, UsageSummary } from "../lib/types";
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
            All figures below are <b className="text-fg">measured</b> from process start and exit times. Token consumption and costs are
            not shown: neither CLI exposes them for interactive sessions through a documented interface DevCorePilot uses yet, and
            DevCorePilot never estimates them from guesses.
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
      </div>
    </div>
  );
}

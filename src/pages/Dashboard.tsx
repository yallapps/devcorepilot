import { motion } from "framer-motion";
import { AlertTriangle, ArrowRight, FolderPlus, Plus } from "lucide-react";
import { ProviderMark } from "../components/badges";
import { SessionRow } from "../components/sessions/SessionCard";
import { Button, Card, EmptyState, PageHeader, SectionTitle } from "../components/ui";
import { AGENTS, providerMeta, relativeTime, sessionLifecycle } from "../lib/utils";
import { useT } from "../i18n";
import { selectSessionsSorted, useApp } from "../stores/app";

function Stat({ label, value, hint, color }: { label: string; value: number | string; hint?: string; color?: string }) {
  return (
    <Card className="px-4 py-3">
      <div className="text-[11px] text-fg-subtle">{label}</div>
      <div className="mt-1 text-2xl font-semibold tabular-nums tracking-tight" style={color ? { color } : undefined}>
        {value}
      </div>
      {hint && <div className="text-[11px] text-fg-subtle">{hint}</div>}
    </Card>
  );
}

export function Dashboard() {
  const t = useT();
  const { sessions, projects, detections, openNewSession, navigate } = useApp();
  const all = selectSessionsSorted(sessions).filter((s) => !s.archived);
  const live = all.filter((s) => s.live);
  const needsInput = live.filter((s) => s.status === "waiting_for_input");
  const orphans = all.filter((s) => sessionLifecycle(s) === "orphaned");
  const recent = all.filter((s) => !s.live).slice(0, 6);

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader
        title={t("pages.dashboard.title")}
        subtitle={t("pages.dashboard.subtitle")}
        actions={
          <Button variant="primary" onClick={() => openNewSession()}>
            <Plus /> {t("pages.dashboard.newSession")}
          </Button>
        }
      />
      <motion.div initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.18 }} className="space-y-7 px-8 py-6">
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
          <Stat label={t("pages.dashboard.statRunning")} value={live.length} />
          <Stat label={t("pages.dashboard.statNeedsInput")} value={needsInput.length} color={needsInput.length ? "var(--warning)" : undefined} />
          <Stat label={t("pages.dashboard.statProjects")} value={projects.length} />
          <Stat label={t("pages.dashboard.statRecorded")} value={all.length} />
        </div>

        {orphans.length > 0 && (
          <Card className="flex items-center gap-3 border-warning/40 px-4 py-3">
            <AlertTriangle className="size-4 text-warning" />
            <div className="flex-1 text-xs">
              {t("pages.dashboard.orphans", { n: orphans.length })}
            </div>
            <Button size="sm" onClick={() => navigate({ name: "recovery" })}>
              {t("pages.dashboard.review")} <ArrowRight />
            </Button>
          </Card>
        )}

        <div className="grid gap-3 md:grid-cols-2">
          {AGENTS.map((p) => {
            const d = detections[p];
            const count = live.filter((s) => s.provider === p).length;
            return (
              <Card key={p} className="flex items-center gap-3 px-4 py-3">
                <ProviderMark provider={p} size={30} />
                <div className="min-w-0 flex-1">
                  <div className="text-[13px] font-medium">{providerMeta[p].label}</div>
                  <div className="text-[11px] text-fg-subtle">
                    {d == null ? t("common.detecting") : d.installed ? t("pages.dashboard.agentRunning", { version: d.version ?? "", n: count }) : t("common.notInstalled")}
                  </div>
                </div>
                {d?.installed === false ? (
                  <Button size="sm" onClick={() => navigate({ name: "provider", id: p })}>{t("pages.dashboard.setUp")}</Button>
                ) : (
                  <Button size="sm" disabled={!d?.installed} onClick={() => openNewSession({ provider: p })}>
                    <Plus /> {t("pages.dashboard.sessionBtn")}
                  </Button>
                )}
              </Card>
            );
          })}
        </div>

        <section>
          <SectionTitle>{t("pages.dashboard.activeSessions")}</SectionTitle>
          <Card className="overflow-hidden">
            {live.length === 0 ? (
              <EmptyState
                title={t("pages.dashboard.noRunning")}
                body={t("pages.dashboard.noRunningBody")}
                action={
                  projects.length === 0 ? (
                    <Button variant="primary" onClick={() => navigate({ name: "projects" })}>
                      <FolderPlus /> {t("pages.dashboard.addProject")}
                    </Button>
                  ) : (
                    <Button variant="primary" onClick={() => openNewSession()}>
                      <Plus /> {t("pages.dashboard.newSession")}
                    </Button>
                  )
                }
              />
            ) : (
              live.map((s) => <SessionRow key={s.id} session={s} />)
            )}
          </Card>
        </section>

        <div className="grid gap-6 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
          <section>
            <SectionTitle action={<button className="text-xs text-accent hover:underline" onClick={() => navigate({ name: "sessions" })}>{t("pages.dashboard.viewAll")}</button>}>
              {t("pages.dashboard.recentSessions")}
            </SectionTitle>
            <Card className="overflow-hidden">
              {recent.length === 0 ? <EmptyState title={t("pages.dashboard.noHistory")} /> : recent.map((s) => <SessionRow key={s.id} session={s} />)}
            </Card>
          </section>
          <section>
            <SectionTitle action={<button className="text-xs text-accent hover:underline" onClick={() => navigate({ name: "projects" })}>{t("pages.dashboard.allProjects")}</button>}>
              {t("pages.dashboard.projects")}
            </SectionTitle>
            <Card className="overflow-hidden">
              {projects.length === 0 ? (
                <EmptyState title={t("pages.dashboard.noProjects")} />
              ) : (
                projects.slice(0, 6).map((p) => (
                  <button key={p.id} onClick={() => navigate({ name: "project", id: p.id })} className="flex w-full items-center justify-between gap-3 border-b border-border px-4 py-2.5 text-left last:border-b-0 hover:bg-hover/50">
                    <div className="min-w-0">
                      <div className="truncate text-[13px] font-medium">{p.name}</div>
                      <div className="truncate text-[11px] text-fg-subtle">{p.path}</div>
                    </div>
                    <span className="shrink-0 text-[11px] text-fg-subtle">{relativeTime(p.lastOpenedAt ?? p.createdAt)}</span>
                  </button>
                ))
              )}
            </Card>
          </section>
        </div>
      </motion.div>
    </div>
  );
}

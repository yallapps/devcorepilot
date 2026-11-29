import { ShieldCheck } from "lucide-react";
import { SessionRow } from "../components/sessions/SessionCard";
import { Card, EmptyState, PageHeader, SectionTitle } from "../components/ui";
import { sessionLifecycle } from "../lib/utils";
import { useT } from "../i18n";
import { selectSessionsSorted, useApp } from "../stores/app";

export function RecoveryPage() {
  const t = useT();
  const sessions = selectSessionsSorted(useApp((s) => s.sessions));
  const orphans = sessions.filter((s) => sessionLifecycle(s) === "orphaned");
  const failed = sessions.filter((s) => !s.live && s.status === "failed" && !s.archived).slice(0, 20);
  const resumable = sessions.filter((s) => sessionLifecycle(s) === "resumable" && !s.archived).slice(0, 20);
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title={t("settings.recovery.title")} subtitle={t("settings.recovery.subtitle")} />
      <div className="space-y-7 px-8 py-6">
        <section>
          <SectionTitle>{t("settings.recovery.orphans")}</SectionTitle>
          <Card className="overflow-hidden">
            {orphans.length === 0 ? (
              <EmptyState icon={<ShieldCheck />} title={t("settings.recovery.noOrphans")} body={t("settings.recovery.noOrphansBody")} />
            ) : (
              <>
                <div className="border-b border-border px-4 py-2 text-xs text-fg-muted">
                  {t("settings.recovery.orphansHelp")}
                </div>
                {orphans.map((s) => <SessionRow key={s.id} session={s} />)}
              </>
            )}
          </Card>
        </section>
        <section>
          <SectionTitle>{t("settings.recovery.resumable")}</SectionTitle>
          <Card className="overflow-hidden">{resumable.length === 0 ? <EmptyState title={t("settings.recovery.nothingToResume")} /> : resumable.map((s) => <SessionRow key={s.id} session={s} />)}</Card>
        </section>
        <section>
          <SectionTitle>{t("settings.recovery.failures")}</SectionTitle>
          <Card className="overflow-hidden">{failed.length === 0 ? <EmptyState title={t("settings.recovery.noFailures")} /> : failed.map((s) => <SessionRow key={s.id} session={s} />)}</Card>
        </section>
      </div>
    </div>
  );
}

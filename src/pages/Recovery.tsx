import { ShieldCheck } from "lucide-react";
import { SessionRow } from "../components/sessions/SessionCard";
import { Card, EmptyState, PageHeader, SectionTitle } from "../components/ui";
import { sessionLifecycle } from "../lib/utils";
import { selectSessionsSorted, useApp } from "../stores/app";

export function RecoveryPage() {
  const sessions = selectSessionsSorted(useApp((s) => s.sessions));
  const orphans = sessions.filter((s) => sessionLifecycle(s) === "orphaned");
  const failed = sessions.filter((s) => !s.live && s.status === "failed" && !s.archived).slice(0, 20);
  const resumable = sessions.filter((s) => sessionLifecycle(s) === "resumable" && !s.archived).slice(0, 20);
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Recovery" subtitle="Sessions left behind by a restart or crash, and how to get back to work." />
      <div className="space-y-7 px-8 py-6">
        <section>
          <SectionTitle>Orphaned processes</SectionTitle>
          <Card className="overflow-hidden">
            {orphans.length === 0 ? (
              <EmptyState icon={<ShieldCheck />} title="No orphaned processes" body="Every recorded agent process is either owned by this instance or has exited." />
            ) : (
              <>
                <div className="border-b border-border px-4 py-2 text-xs text-fg-muted">
                  These processes were started by a previous DevCorePilot run that did not shut down cleanly. A pseudo-terminal cannot be re-attached
                  across processes, so you can terminate them; their conversations remain resumable through the provider.
                </div>
                {orphans.map((s) => <SessionRow key={s.id} session={s} />)}
              </>
            )}
          </Card>
        </section>
        <section>
          <SectionTitle>Resumable sessions</SectionTitle>
          <Card className="overflow-hidden">{resumable.length === 0 ? <EmptyState title="Nothing to resume" /> : resumable.map((s) => <SessionRow key={s.id} session={s} />)}</Card>
        </section>
        <section>
          <SectionTitle>Recent failures</SectionTitle>
          <Card className="overflow-hidden">{failed.length === 0 ? <EmptyState title="No failed sessions" /> : failed.map((s) => <SessionRow key={s.id} session={s} />)}</Card>
        </section>
      </div>
    </div>
  );
}

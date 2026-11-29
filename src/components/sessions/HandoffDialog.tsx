import { ArrowRightLeft, Info } from "lucide-react";
import { useEffect, useState } from "react";
import { useT, dateLocale } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { ProviderId, Session } from "../../lib/types";
import { AGENTS, providerMeta } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { Button, Dialog, Label, Select, Spinner, Textarea } from "../ui";

/** Cross-agent handoff: the user reviews and edits the package before anything is sent. */
export function HandoffDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const t = useT();
  const { upsertSession, openInWorkspace, toast, detections } = useApp();
  const [target, setTarget] = useState<ProviderId>(session.provider === "claude-code" ? "codex" : "claude-code");
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.handoffDraft(session.id).then(setText, (e) => setError(errorMessage(e)));
  }, [session.id]);

  const installed = detections[target]?.installed !== false;

  const launch = async () => {
    if (!text) return;
    setBusy(true);
    try {
      const s = await api.sessionCreate({
        provider: target,
        projectId: session.projectId ?? undefined,
        cwd: session.cwd,
        worktreePath: session.worktreePath ?? undefined,
        name: t("sessions.hand.namePrefix", { name: session.name }).slice(0, 200),
        initialPrompt: text,
      });
      upsertSession(s);
      openInWorkspace(s.id);
      toast({ kind: "success", title: t("sessions.hand.done", { name: providerMeta[target].label }) });
      onClose();
    } catch (e) {
      toast({ kind: "error", title: t("sessions.hand.failed"), body: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("sessions.hand.title")}
      description={t("sessions.hand.desc")}
      width="max-w-3xl"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" loading={busy} disabled={!text?.trim() || !installed || text.length > 20000} onClick={launch}>
            <ArrowRightLeft /> {t("sessions.hand.launchIn", { name: providerMeta[target].label })}
          </Button>
        </>
      }
    >
      <div className="mb-3 flex items-start gap-2 rounded-md border border-border bg-panel-2 p-2.5 text-xs text-fg-muted">
        <Info className="mt-0.5 size-3.5 shrink-0 text-info" />
        {t("sessions.hand.info")}
      </div>
      <div className="mb-3 w-56">
        <Label>{t("sessions.hand.target")}</Label>
        <Select value={target} onChange={(e) => setTarget(e.target.value as ProviderId)}>
          {AGENTS.filter((p) => p !== session.provider).map((p) => <option key={p} value={p}>{providerMeta[p].label}</option>)}
        </Select>
        {!installed && <div className="mt-1 text-xs text-danger">{t("sessions.hand.notInstalled", { name: providerMeta[target].label })}</div>}
      </div>
      {error && <div className="text-xs text-danger">{error}</div>}
      {text === null && !error ? (
        <div className="flex items-center gap-2 py-10 text-xs text-fg-muted">
          <Spinner /> {t("sessions.hand.building")}
        </div>
      ) : (
        text !== null && (
          <>
            <Textarea className="h-[42vh] font-mono text-xs" value={text} onChange={(e) => setText(e.target.value)} />
            <div className="mt-1 text-right text-[11px] text-fg-subtle">
              {t("sessions.hand.counter", { n: text.length.toLocaleString(dateLocale()) })}
            </div>
          </>
        )
      )}
    </Dialog>
  );
}

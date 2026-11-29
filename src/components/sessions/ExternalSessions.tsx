import { ChevronDown, ChevronRight, Copy, Play, RefreshCw, Swords } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { tr, useT } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { ExternalSession, ProviderId } from "../../lib/types";
import { relativeTime } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderMark } from "../badges";
import { Button, Card, ConfirmDialog, Spinner, Tooltip } from "../ui";

function label(s: ExternalSession) {
  return s.title || s.firstPrompt || `${s.providerSessionId.slice(0, 8)}…`;
}

/**
 * Conversations started outside DevCorePilot. Running Claude sessions come from the documented
 * `claude agents --json`; history is read best effort from the providers' own files and flagged.
 */
export function ExternalSessions({ provider }: { provider?: ProviderId }) {
  const t = useT();
  const { upsertSession, openInWorkspace, toast } = useApp();
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<ExternalSession[] | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [takeOver, setTakeOver] = useState<ExternalSession | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const r = await api.externalSessionsList(80);
      setItems(r.sessions);
      setWarnings(r.warnings);
    } catch (e) {
      toast({ kind: "error", title: tr("sessions.ext.cannotList"), body: errorMessage(e) });
    } finally {
      setLoading(false);
    }
  }, [toast]);
  useEffect(() => {
    if (open && items == null) void load();
  }, [open, items, load]);

  const openIt = async (s: ExternalSession, fork: boolean, takeOverConfirmed = false) => {
    if (!s.cwd) return;
    setBusy(s.providerSessionId + (fork ? ":fork" : ""));
    try {
      const rec = await api.externalSessionOpen({
        provider: s.provider,
        providerSessionId: s.providerSessionId,
        cwd: s.cwd,
        name: label(s).slice(0, 120) + (fork ? tr("sessions.ext.copySuffix") : ""),
        fork,
        takeOver: takeOverConfirmed,
      });
      upsertSession({ ...rec, live: rec.pid != null && !rec.endedAt });
      openInWorkspace(rec.id);
      setItems((v) => v?.filter((x) => fork || x.providerSessionId !== s.providerSessionId) ?? v);
    } catch (e) {
      toast({ kind: "error", title: fork ? tr("sessions.ext.copyNotOpened") : tr("sessions.ext.notResumed"), body: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };

  const list = (items ?? []).filter((s) => !provider || s.provider === provider);
  return (
    <div className="mt-6">
      <div className="mb-2 flex items-center gap-2">
        <button className="flex items-center gap-1.5 text-[13px] font-semibold" onClick={() => setOpen((o) => !o)} aria-expanded={open}>
          {open ? <ChevronDown className="size-4" /> : <ChevronRight className="size-4" />}
          {t("sessions.ext.title")}
        </button>
        <span className="text-[11px] text-fg-subtle">{t("sessions.ext.subtitle")}</span>
        {open && (
          <Button size="sm" variant="ghost" className="ml-auto" loading={loading} onClick={() => void load()}>
            <RefreshCw /> {t("common.refresh")}
          </Button>
        )}
      </div>
      {open && (
        <Card className="overflow-hidden">
          {warnings.map((w) => (
            <div key={w} className="border-b border-border px-4 py-2 text-[11px] text-warning">{w}</div>
          ))}
          {items == null ? (
            <div className="flex justify-center py-6"><Spinner /></div>
          ) : list.length === 0 ? (
            <div className="px-4 py-4 text-xs text-fg-subtle">{t("sessions.ext.nothing")}</div>
          ) : (
            list.map((s) => (
              <div key={`${s.provider}:${s.providerSessionId}`} className="flex items-center gap-3 border-b border-border px-4 py-2.5 last:border-b-0">
                <ProviderMark provider={s.provider} size={18} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-[13px] font-medium">{label(s)}</span>
                    {s.active && (
                      <span className="shrink-0 rounded bg-success/15 px-1.5 py-px text-[10px] text-success">
                        {t("sessions.ext.runningElsewhere")}{s.status ? ` · ${s.status}` : ""}{s.kind === "background" ? ` · ${t("sessions.ext.background")}` : ""}
                      </span>
                    )}
                    {s.confidence === "best-effort" && (
                      <Tooltip label={t("sessions.ext.bestEffortTip", { source: s.source })}>
                        <span className="shrink-0 rounded border border-border px-1.5 py-px text-[10px] text-fg-subtle">{t("sessions.ext.bestEffort")}</span>
                      </Tooltip>
                    )}
                  </div>
                  <div className="truncate text-[11px] text-fg-subtle">
                    {s.cwd ?? t("sessions.ext.unknownFolder")} · {s.updatedAt ? relativeTime(s.updatedAt) : "—"}
                    {s.title && s.firstPrompt ? ` · ${s.firstPrompt}` : ""}
                  </div>
                </div>
                <div className="flex shrink-0 gap-1">
                  {s.active && s.provider === "claude-code" ? (
                    <Tooltip label={t("sessions.ext.takeOverTip")}>
                      <Button size="sm" variant="secondary" disabled={!s.cwd || busy != null} onClick={() => setTakeOver(s)}>
                        <Swords /> {t("sessions.ext.takeOver")}
                      </Button>
                    </Tooltip>
                  ) : (
                    <Tooltip label={s.provider === "codex" ? t("sessions.ext.resumeTipCodex") : t("sessions.ext.resumeTip")}>
                      <Button size="sm" variant="secondary" disabled={!s.cwd || busy != null} loading={busy === s.providerSessionId} onClick={() => void openIt(s, false)}>
                        <Play /> {t("sessions.act.resume")}
                      </Button>
                    </Tooltip>
                  )}
                  <Tooltip label={t("sessions.ext.copyTip")}>
                    <Button size="sm" variant="ghost" disabled={!s.cwd || busy != null} loading={busy === s.providerSessionId + ":fork"} onClick={() => void openIt(s, true)}>
                      <Copy /> {t("sessions.ext.copy")}
                    </Button>
                  </Tooltip>
                </div>
              </div>
            ))
          )}
        </Card>
      )}
      <ConfirmDialog
        open={takeOver != null}
        onOpenChange={(o) => !o && setTakeOver(null)}
        title={t("sessions.ext.takeOverTitle")}
        danger
        confirmLabel={t("sessions.ext.takeOverConfirm")}
        body={
          takeOver?.kind === "background"
            ? t("sessions.ext.takeOverBg")
            : t("sessions.ext.takeOverProc", { pid: takeOver?.pid ?? "?" })
        }
        onConfirm={async () => {
          const s = takeOver;
          setTakeOver(null);
          if (s) await openIt(s, false, true);
        }}
      />
    </div>
  );
}

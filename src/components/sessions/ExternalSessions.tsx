import { ChevronDown, ChevronRight, Copy, Play, RefreshCw, Swords } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { tr, useT } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { ExternalSession, ProviderId } from "../../lib/types";
import { relativeTime } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { externalLabel, useExternal } from "../../lib/external";
import { ProviderMark } from "../badges";
import { Button, Card, ConfirmDialog, Spinner, Tooltip } from "../ui";

const label = externalLabel;

/**
 * Conversations started outside DevCorePilot. Running Claude sessions come from the documented
 * `claude agents --json`; history is read best effort from the providers' own files and flagged.
 */
export function ExternalSessions({ provider }: { provider?: ProviderId }) {
  const t = useT();
  const { upsertSession, openInWorkspace, toast } = useApp();
  const [open, setOpen] = useState(false);
  // The sidebar's "elsewhere on this computer" list unfolds this section.
  const focus = useExternal((s) => s.focus);
  useEffect(() => {
    if (focus) {
      setOpen(true);
      void load();
      useExternal.setState({ focus: false });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);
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
              <div key={`${s.provider}:${s.providerSessionId || `pid:${s.pid}`}`} className="flex items-center gap-3 border-b border-border px-4 py-2.5 last:border-b-0">
                <ProviderMark provider={s.provider} size={18} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-[13px] font-medium">{label(s)}</span>
                    {s.active && (
                      <span className="shrink-0 rounded bg-success/15 px-1.5 py-px text-[10px] text-success">
                        {t("sessions.ext.runningElsewhere")}
                        {" · "}
                        {s.status === "idle" ? t("sessions.ext.idle") : s.status === "busy" ? t("sessions.ext.busy") : s.status ?? t("sessions.ext.statusUnknown")}
                        {s.kind === "background" ? ` · ${t("sessions.ext.background")}` : ""}
                      </span>
                    )}
                    {s.launcher && <span className="shrink-0 text-[10px] text-fg-subtle">{t("sessions.ext.startedBy", { launcher: s.launcher })}</span>}
                    {s.confidence === "process" && (
                      <Tooltip label={t("sessions.ext.processTip")}>
                        <span className="shrink-0 rounded border border-border px-1.5 py-px text-[10px] text-fg-subtle">{t("sessions.ext.process")}</span>
                      </Tooltip>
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
                  {!s.providerSessionId ? (
                    <Tooltip label={t("sessions.ext.noIdTip")}>
                      <span className="px-2 text-[11px] text-fg-subtle">PID {s.pid}</span>
                    </Tooltip>
                  ) : s.active && s.provider === "claude-code" ? (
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
                  {s.providerSessionId && (
                  <Tooltip label={t("sessions.ext.copyTip")}>
                    <Button size="sm" variant="ghost" disabled={!s.cwd || busy != null} loading={busy === s.providerSessionId + ":fork"} onClick={() => void openIt(s, true)}>
                      <Copy /> {t("sessions.ext.copy")}
                    </Button>
                  </Tooltip>
                  )}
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

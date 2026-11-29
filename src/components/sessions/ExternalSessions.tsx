import { ChevronDown, ChevronRight, Copy, Play, RefreshCw, Swords } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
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
      toast({ kind: "error", title: "Cannot list outside sessions", body: errorMessage(e) });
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
        name: label(s).slice(0, 120) + (fork ? " (copy)" : ""),
        fork,
        takeOver: takeOverConfirmed,
      });
      upsertSession({ ...rec, live: rec.pid != null && !rec.endedAt });
      openInWorkspace(rec.id);
      setItems((v) => v?.filter((x) => fork || x.providerSessionId !== s.providerSessionId) ?? v);
    } catch (e) {
      toast({ kind: "error", title: fork ? "Copy not opened" : "Not resumed", body: errorMessage(e) });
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
          Outside DevCorePilot
        </button>
        <span className="text-[11px] text-fg-subtle">conversations started in other terminals or apps</span>
        {open && (
          <Button size="sm" variant="ghost" className="ml-auto" loading={loading} onClick={() => void load()}>
            <RefreshCw /> Refresh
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
            <div className="px-4 py-4 text-xs text-fg-subtle">Nothing found outside DevCorePilot.</div>
          ) : (
            list.map((s) => (
              <div key={`${s.provider}:${s.providerSessionId}`} className="flex items-center gap-3 border-b border-border px-4 py-2.5 last:border-b-0">
                <ProviderMark provider={s.provider} size={18} />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span className="truncate text-[13px] font-medium">{label(s)}</span>
                    {s.active && (
                      <span className="shrink-0 rounded bg-success/15 px-1.5 py-px text-[10px] text-success">
                        running elsewhere{s.status ? ` · ${s.status}` : ""}{s.kind === "background" ? " · background" : ""}
                      </span>
                    )}
                    {s.confidence === "best-effort" && (
                      <Tooltip label={`Read from ${s.source}: the provider documents where these files are, not their format.`}>
                        <span className="shrink-0 rounded border border-border px-1.5 py-px text-[10px] text-fg-subtle">best effort</span>
                      </Tooltip>
                    )}
                  </div>
                  <div className="truncate text-[11px] text-fg-subtle">
                    {s.cwd ?? "unknown folder"} · {s.updatedAt ? relativeTime(s.updatedAt) : "—"}
                    {s.title && s.firstPrompt ? ` · ${s.firstPrompt}` : ""}
                  </div>
                </div>
                <div className="flex shrink-0 gap-1">
                  {s.active && s.provider === "claude-code" ? (
                    <Tooltip label="Stop it where it runs (after confirmation), then continue it here">
                      <Button size="sm" variant="secondary" disabled={!s.cwd || busy != null} onClick={() => setTakeOver(s)}>
                        <Swords /> Take over
                      </Button>
                    </Tooltip>
                  ) : (
                    <Tooltip label={s.provider === "codex" ? "Continue this conversation here (make sure it is not open elsewhere)" : "Continue this conversation here"}>
                      <Button size="sm" variant="secondary" disabled={!s.cwd || busy != null} loading={busy === s.providerSessionId} onClick={() => void openIt(s, false)}>
                        <Play /> Resume
                      </Button>
                    </Tooltip>
                  )}
                  <Tooltip label="Open a copy of the conversation; the original is left untouched">
                    <Button size="sm" variant="ghost" disabled={!s.cwd || busy != null} loading={busy === s.providerSessionId + ":fork"} onClick={() => void openIt(s, true)}>
                      <Copy /> Copy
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
        title="Take over this conversation?"
        danger
        confirmLabel="Stop it there & resume here"
        body={
          takeOver?.kind === "background"
            ? "The background session will be stopped with “claude stop”, then the conversation continues in DevCorePilot."
            : `The Claude Code process running it (PID ${takeOver?.pid ?? "?"}) will be terminated — unsaved input typed in that terminal is lost. The conversation then continues in DevCorePilot.`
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

import { useState } from "react";
import { tr } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import { externalLabel } from "../../lib/external";
import type { ExternalSession } from "../../lib/types";
import { useApp } from "../../stores/app";

/**
 * Opens a session started outside DevCorePilot here, through the agent's documented resume / fork
 * options, then shows it in the workspace (selected). A Claude conversation running elsewhere is
 * only taken over after the user confirmed it (it is stopped there first, TD-019).
 */
export function useExternalOpen(onOpened?: (s: ExternalSession, fork: boolean) => void) {
  const { upsertSession, openInWorkspace, toast } = useApp();
  const [busy, setBusy] = useState<string | null>(null);
  const open = async (s: ExternalSession, fork: boolean, takeOver = false) => {
    if (!s.cwd || !s.providerSessionId) return;
    setBusy(s.providerSessionId + (fork ? ":fork" : ""));
    try {
      const rec = await api.externalSessionOpen({
        provider: s.provider,
        providerSessionId: s.providerSessionId,
        cwd: s.cwd,
        name: externalLabel(s).slice(0, 120) + (fork ? tr("sessions.ext.copySuffix") : ""),
        fork,
        takeOver,
      });
      upsertSession({ ...rec, live: rec.pid != null && !rec.endedAt });
      openInWorkspace(rec.id); // shows the workspace with this session selected
      onOpened?.(s, fork);
      toast({ kind: "success", title: fork ? tr("sessions.ext.copyOpened") : tr("sessions.ext.resumedHere"), body: externalLabel(s) });
    } catch (e) {
      toast({ kind: "error", title: fork ? tr("sessions.ext.copyNotOpened") : tr("sessions.ext.notResumed"), body: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };
  return { open, busy };
}

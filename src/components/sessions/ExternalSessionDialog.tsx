import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Copy, FolderOpen, MessageSquareText, Play, Plus, Swords } from "lucide-react";
import { useState } from "react";
import { useT } from "../../i18n";
import { externalLabel } from "../../lib/external";
import { api, errorMessage } from "../../lib/api";
import { samePath } from "../../lib/utils";
import type { ExternalSession } from "../../lib/types";
import { providerMeta, relativeTime } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderMark } from "../badges";
import { Button, ConfirmDialog, Dialog } from "../ui";
import { ConversationDialog } from "./ConversationDialog";
import { useExternalOpen } from "./useExternalOpen";

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[110px_minmax(0,1fr)] gap-2 py-1 text-xs">
      <span className="text-fg-subtle">{label}</span>
      <span className="selectable break-all text-fg">{children}</span>
    </div>
  );
}

/**
 * A session running elsewhere on this computer, opened from the sidebar: what it is, where, what
 * started it, and how to continue it here (copy, take over, or a new session in its folder).
 * Its terminal belongs to the program that started it and cannot be attached to.
 */
export function ExternalSessionDialog({ session: s, onClose }: { session: ExternalSession; onClose: () => void }) {
  const t = useT();
  const { openNewSession, upsertProject, toast } = useApp();
  // A new session in this folder: the folder becomes a project if it is not one yet.
  const newHere = async () => {
    try {
      let projectId = s.projectId ?? useApp.getState().projects.find((p) => s.cwd && samePath(p.path, s.cwd))?.id;
      if (!projectId && s.cwd) {
        const p = await api.projectAdd(s.cwd);
        upsertProject(p);
        projectId = p.id;
      }
      onClose();
      openNewSession({ provider: s.provider, projectId });
    } catch (e) {
      toast({ kind: "error", title: t("sessions.new.projectNotAdded"), body: errorMessage(e) });
    }
  };
  const { open, busy } = useExternalOpen(() => onClose());
  const [confirmTakeOver, setConfirmTakeOver] = useState(false);
  const [conversation, setConversation] = useState(false);
  const running = s.active;
  const claudeRunning = running && s.provider === "claude-code";
  const status = s.status === "busy" ? t("sessions.ext.busy") : s.status === "idle" ? t("sessions.ext.idle") : t("sessions.ext.statusUnknown");

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={externalLabel(s)} description={t("sessions.ext.dialogIntro")} width="max-w-lg">
      <div className="space-y-4">
        <div className="flex items-center gap-2.5">
          <ProviderMark provider={s.provider} size={24} />
          <span className="text-[13px] font-medium">{providerMeta[s.provider].label}</span>
          {running && <span className="rounded bg-accent-soft px-1.5 py-px text-[11px] text-accent">{t("sessions.ext.runningElsewhere")} · {status}</span>}
        </div>
        <div>
          <Row label={t("sessions.ext.folder")}>{s.cwd ?? t("sessions.ext.unknownFolder")}</Row>
          {s.launcher && <Row label={t("sessions.ext.launcher")}>{s.launcher}</Row>}
          {s.pid != null && <Row label="PID">{s.pid}</Row>}
          {s.updatedAt && <Row label={running ? t("sessions.ext.started") : t("sessions.ext.lastActivity")}>{relativeTime(s.updatedAt)}</Row>}
          {s.providerSessionId && <Row label={t("sessions.ext.sessionId")}>{s.providerSessionId}</Row>}
          <Row label={t("sessions.ext.source")}>{s.confidence === "process" ? t("sessions.ext.processTip") : s.source}</Row>
        </div>

        {running && <p className="text-[11px] text-fg-subtle">{t("sessions.ext.cannotAttach")}</p>}

        <div className="flex flex-wrap gap-2">
          {s.providerSessionId && s.cwd && (
            <>
              <Button variant="primary" loading={busy === s.providerSessionId + ":fork"} disabled={busy != null} onClick={() => void open(s, true)}>
                <Copy /> {t("sessions.ext.openCopy")}
              </Button>
              {claudeRunning ? (
                <Button variant="secondary" disabled={busy != null} onClick={() => setConfirmTakeOver(true)}>
                  <Swords /> {t("sessions.ext.takeOverHere")}
                </Button>
              ) : (
                <Button variant="secondary" loading={busy === s.providerSessionId} disabled={busy != null} onClick={() => void open(s, false)}>
                  <Play /> {t("sessions.ext.resumeHere")}
                </Button>
              )}
            </>
          )}
          {s.provider === "claude-code" && s.providerSessionId && (
            <Button variant="ghost" onClick={() => setConversation(true)}>
              <MessageSquareText /> {t("sessions.conv.open")}
            </Button>
          )}
          {s.cwd && (
            <Button
              variant="ghost"
              onClick={() => void newHere()}
            >
              <Plus /> {t("sessions.ext.newHere")}
            </Button>
          )}
          {s.cwd && (
            <Button variant="ghost" onClick={() => void revealItemInDir(s.cwd!).catch(() => {})}>
              <FolderOpen /> {t("sessions.ext.reveal")}
            </Button>
          )}
        </div>
        {!s.providerSessionId && <p className="text-[11px] text-fg-subtle">{t("sessions.ext.noIdTip")}</p>}
      </div>
      {conversation && (
        <ConversationDialog target={{ provider: s.provider, providerSessionId: s.providerSessionId }} title={externalLabel(s)} onClose={() => setConversation(false)} />
      )}
      <ConfirmDialog
        open={confirmTakeOver}
        onOpenChange={setConfirmTakeOver}
        title={t("sessions.ext.takeOverTitle")}
        danger
        confirmLabel={t("sessions.ext.takeOverConfirm")}
        body={s.kind === "background" ? t("sessions.ext.takeOverBg") : t("sessions.ext.takeOverProc", { pid: s.pid ?? "?" })}
        onConfirm={() => open(s, false, true)}
      />
    </Dialog>
  );
}

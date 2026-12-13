import {
  Archive,
  ArchiveRestore,
  ArrowRightLeft,
  Bell,
  BellOff,
  CalendarClock,
  Code2,
  Copy,
  FileDown,
  FolderOpen,
  Hash,
  LayoutTemplate,
  MessageSquareText,
  Tags,
  MoreHorizontal,
  Pencil,
  Pin,
  PinOff,
  Play,
  Plus,
  RotateCcw,
  Skull,
  Square,
  SquareTerminal,
  Trash2,
} from "lucide-react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { type ReactElement, useEffect, useState } from "react";
import { copyText } from "../../lib/clipboard";
import { useT } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { EditorInfo, Session } from "../../lib/types";
import { sessionLifecycle } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ConversationDialog } from "./ConversationDialog";
import { HandoffDialog } from "./HandoffDialog";
import { ExportDialog, OrganizeDialog, ScheduleDialog } from "./OrganizeDialogs";
import { Button, ConfirmDialog, ContextMenu, Dialog, IconButton, Input, Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui";

export function useSessionCommands() {
  const t = useT();
  const { upsertSession, dropSession, openInWorkspace, toast } = useApp();
  return {
    open: (s: Session) => openInWorkspace(s.id),
    resume: async (s: Session) => {
      try {
        const r = await api.sessionResume(s.id);
        upsertSession(r);
        openInWorkspace(r.id);
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotResume"), body: errorMessage(e) });
      }
    },
    stop: async (s: Session) => {
      try {
        await api.sessionStop(s.id);
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotStop"), body: errorMessage(e) });
      }
    },
    killOrphan: async (s: Session) => {
      try {
        await api.sessionKillOrphan(s.id);
        upsertSession(await api.sessionGet(s.id));
        toast({ kind: "success", title: t("sessions.act.orphanKilled") });
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotKill"), body: errorMessage(e) });
      }
    },
    rename: async (s: Session, name: string) => {
      try {
        await api.sessionRename(s.id, name);
        upsertSession({ id: s.id, name: name.trim() });
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotRename"), body: errorMessage(e) });
      }
    },
    archive: async (s: Session, archived: boolean) => {
      try {
        await api.sessionArchive(s.id, archived);
        upsertSession({ id: s.id, archived });
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotUpdate"), body: errorMessage(e) });
      }
    },
    remove: async (s: Session) => {
      try {
        await api.sessionDelete(s.id);
        dropSession(s.id);
      } catch (e) {
        toast({ kind: "error", title: t("sessions.act.cannotDelete"), body: errorMessage(e) });
      }
    },
  };
}

/** Primary action for a session given its lifecycle. */
export function SessionPrimaryAction({ session, size = "sm" }: { session: Session; size?: "sm" | "md" }) {
  const t = useT();
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [busy, setBusy] = useState(false);
  const run = (f: () => Promise<void> | void) => async () => {
    setBusy(true);
    try {
      await f();
    } finally {
      setBusy(false);
    }
  };
  if (lc === "live")
    return (
      <Button size={size} onClick={() => cmd.open(session)}>
        <SquareTerminal /> {t("sessions.act.open")}
      </Button>
    );
  if (lc === "resumable")
    return (
      <Button size={size} loading={busy} onClick={run(() => cmd.resume(session))}>
        <RotateCcw /> {session.provider === "shell" ? t("sessions.act.newShell") : t("sessions.act.resume")}
      </Button>
    );
  if (lc === "orphaned")
    return (
      <Button size={size} variant="outline" loading={busy} onClick={run(() => cmd.killOrphan(session))}>
        <Skull /> {t("sessions.act.terminate")}
      </Button>
    );
  return null;
}

/** Per-session notification mute (setting `notifications.muted.<id>`, read by the backend). */
export function useSessionMute(sessionId: string): [boolean, (v: boolean) => Promise<void>] {
  const muted = useApp((s) => s.settings[`notifications.muted.${sessionId}`] === true);
  const setSetting = useApp((s) => s.setSetting);
  return [muted, (v: boolean) => setSetting(`notifications.muted.${sessionId}`, v)];
}

/** Bell toggle for a session's notifications. */
export function MuteButton({ sessionId }: { sessionId: string }) {
  const t = useT();
  const [muted, setMuted] = useSessionMute(sessionId);
  return (
    <IconButton
      label={muted ? t("sessions.act.unmuteTip") : t("sessions.act.muteTip")}
      onClick={() => void setMuted(!muted)}
      className={muted ? "text-warning" : undefined}
      aria-pressed={muted}
    >
      {muted ? <BellOff /> : <Bell />}
    </IconButton>
  );
}

/**
 * Every action on a session. Without `children`: a "…" button opening them. With `children` (one
 * element, e.g. a sidebar row): the same actions on a right-click of that element.
 */
export function SessionMenu({ session, children }: { session: Session; children?: ReactElement }) {
  const t = useT();
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [confirm, setConfirm] = useState<null | "stop" | "delete">(null);
  const [renaming, setRenaming] = useState(false);
  const [handoff, setHandoff] = useState(false);
  const [name, setName] = useState(session.name);
  const [muted, setMuted] = useSessionMute(session.id);
  const [dialog, setDialog] = useState<null | "organize" | "schedule" | "export" | "conversation">(null);
  const editors = useEditors();
  const toast = useApp((s) => s.toast);
  const upsertSession = useApp((s) => s.upsertSession);
  const openNewSession = useApp((s) => s.openNewSession);
  const folder = session.worktreePath ?? session.cwd;

  const items = (
    <>
          {lc === "live" && (
            <MenuItem onSelect={() => cmd.open(session)}>
              <SquareTerminal /> {t("sessions.act.openTerminal")}
            </MenuItem>
          )}
          {lc === "resumable" && (
            <MenuItem onSelect={() => void cmd.resume(session)}>
              <Play /> {session.provider === "shell" ? t("sessions.act.newShellHere") : t("sessions.act.resume")}
            </MenuItem>
          )}
          {lc !== "live" && (
            <MenuItem onSelect={() => cmd.open(session)}>
              <SquareTerminal /> {t("sessions.act.viewOutput")}
            </MenuItem>
          )}
          {session.provider !== "shell" && (
            <MenuItem onSelect={() => setDialog("conversation")}>
              <MessageSquareText /> {t("sessions.conv.open")}
            </MenuItem>
          )}
          <MenuItem onSelect={() => openNewSession({ provider: session.provider, projectId: session.projectId ?? undefined, worktreePath: session.worktreePath ?? undefined })}>
            <Plus /> {t("sessions.act.newHere")}
          </MenuItem>
          <MenuSeparator />
          <MenuItem
            onSelect={() => {
              setName(session.name);
              setRenaming(true);
            }}
          >
            <Pencil /> {t("sessions.act.rename")}
          </MenuItem>
          <MenuItem
            onSelect={() =>
              void api
                .sessionSetPinned(session.id, !session.pinned)
                .then(upsertSession)
                .catch((e) => toast({ kind: "error", title: t("sessions.act.cannotUpdate"), body: errorMessage(e) }))
            }
          >
            {session.pinned ? <PinOff /> : <Pin />} {session.pinned ? t("sessions.act.unpin") : t("sessions.act.pin")}
          </MenuItem>
          <MenuItem onSelect={() => setDialog("organize")}>
            <Tags /> {t("sessions.act.organize")}
          </MenuItem>
          {lc === "live" && (
            <MenuItem onSelect={() => setDialog("schedule")}>
              <CalendarClock /> {t("sessions.act.schedule")}
            </MenuItem>
          )}
          <MenuItem onSelect={() => setDialog("export")}>
            <FileDown /> {t("sessions.act.export")}
          </MenuItem>
          <MenuSeparator />
          <MenuItem onSelect={() => void revealItemInDir(folder).catch((e) => toast({ kind: "error", title: t("sessions.act.cannotReveal"), body: errorMessage(e) }))}>
            <FolderOpen /> {t("sessions.act.reveal")}
          </MenuItem>
          <MenuItem onSelect={() => void copyText(folder)}>
            <Copy /> {t("sessions.act.copyPath")}
          </MenuItem>
          {session.providerSessionId && (
            <MenuItem onSelect={() => void copyText(session.providerSessionId!)}>
              <Hash /> {t("sessions.act.copyConversationId")}
            </MenuItem>
          )}
          {editors.map((ed) => (
            <MenuItem
              key={ed.id}
              onSelect={() =>
                void api.openInEditor(ed.id, session.worktreePath ?? session.cwd).catch((e) => toast({ kind: "error", title: t("sessions.act.cannotOpenEditor", { name: ed.label }), body: errorMessage(e) }))
              }
            >
              <Code2 /> {t("sessions.act.openInEditor", { name: ed.label })}
            </MenuItem>
          ))}
          <MenuItem
            onSelect={async () => {
              try {
                const tpl = await api.templateSave({
                  name: session.name.slice(0, 100),
                  provider: session.provider,
                  projectId: session.projectId,
                  sessionName: session.name,
                  initialPrompt: null,
                  groupId: session.groupId,
                  launch: session.launchOptions ?? null,
                });
                toast({ kind: "success", title: t("sessions.act.templateSaved"), body: t("sessions.act.templateSavedBody", { name: tpl.name }) });
              } catch (e) {
                toast({ kind: "error", title: t("sessions.act.templateNotSaved"), body: errorMessage(e) });
              }
            }}
          >
            <LayoutTemplate /> {t("sessions.act.saveTemplate")}
          </MenuItem>
          <MenuItem onSelect={() => void setMuted(!muted)}>
            {muted ? <Bell /> : <BellOff />} {muted ? t("sessions.act.unmute") : t("sessions.act.mute")}
          </MenuItem>
          {session.provider !== "shell" && (
            <MenuItem onSelect={() => setHandoff(true)}>
              <ArrowRightLeft /> {t("sessions.act.handoff")}
            </MenuItem>
          )}
          {lc === "orphaned" && (
            <MenuItem onSelect={() => void cmd.killOrphan(session)}>
              <Skull /> {t("sessions.act.killOrphan")}
            </MenuItem>
          )}
          <MenuSeparator />
          {lc === "live" ? (
            <MenuItem danger onSelect={() => setConfirm("stop")}>
              <Square /> {t("sessions.act.stop")}
            </MenuItem>
          ) : (
            <>
              <MenuItem onSelect={() => void cmd.archive(session, !session.archived)}>
                {session.archived ? <ArchiveRestore /> : <Archive />} {session.archived ? t("sessions.act.unarchive") : t("sessions.act.archive")}
              </MenuItem>
              <MenuItem danger onSelect={() => setConfirm("delete")}>
                <Trash2 /> {t("sessions.act.deleteRecord")}
              </MenuItem>
            </>
          )}
    </>
  );

  return (
    <>
      {children ? (
        <ContextMenu items={items}>{children}</ContextMenu>
      ) : (
        <Menu>
          <MenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label={t("sessions.act.menu")}>
              <MoreHorizontal />
            </Button>
          </MenuTrigger>
          <MenuContent>{items}</MenuContent>
        </Menu>
      )}

      <ConfirmDialog
        open={confirm === "stop"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("sessions.act.stopTitle")}
        danger
        confirmLabel={t("sessions.act.stop")}
        body={
          <>
            {t("sessions.act.stopBody")}
            {session.providerSessionId ? "" : t("sessions.act.stopBodyNoId")}.
          </>
        }
        onConfirm={() => cmd.stop(session)}
      />
      <ConfirmDialog
        open={confirm === "delete"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("sessions.act.deleteTitle")}
        danger
        confirmLabel={t("common.delete")}
        body={t("sessions.act.deleteBody")}
        onConfirm={() => cmd.remove(session)}
      />
      <Dialog
        open={renaming}
        onOpenChange={setRenaming}
        title={t("sessions.act.renameTitle")}
        width="max-w-sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setRenaming(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              disabled={!name.trim()}
              onClick={async () => {
                await cmd.rename(session, name);
                setRenaming(false);
              }}
            >
              {t("common.save")}
            </Button>
          </>
        }
      >
        <Input autoFocus value={name} maxLength={200} onChange={(e) => setName(e.target.value)} />
      </Dialog>
      {handoff && <HandoffDialog session={session} onClose={() => setHandoff(false)} />}
      {dialog === "organize" && <OrganizeDialog session={session} onClose={() => setDialog(null)} />}
      {dialog === "schedule" && <ScheduleDialog session={session} onClose={() => setDialog(null)} />}
      {dialog === "export" && <ExportDialog session={session} onClose={() => setDialog(null)} />}
      {dialog === "conversation" && <ConversationDialog target={{ sessionId: session.id }} title={session.name} onClose={() => setDialog(null)} />}
    </>
  );
}

let editorsCache: Promise<EditorInfo[]> | null = null;
/** Editors with a command-line launcher on the PATH (detected once per app run). */
export function useEditors(): EditorInfo[] {
  const [list, setList] = useState<EditorInfo[]>([]);
  useEffect(() => {
    editorsCache ??= api.editorsList().catch(() => []);
    void editorsCache.then(setList);
  }, []);
  return list;
}

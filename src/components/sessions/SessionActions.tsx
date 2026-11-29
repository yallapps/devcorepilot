import {
  Archive,
  ArchiveRestore,
  ArrowRightLeft,
  Bell,
  BellOff,
  CalendarClock,
  Code2,
  FileDown,
  LayoutTemplate,
  Tags,
  MoreHorizontal,
  Pencil,
  Play,
  RotateCcw,
  Skull,
  Square,
  SquareTerminal,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { EditorInfo, Session } from "../../lib/types";
import { sessionLifecycle } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { HandoffDialog } from "./HandoffDialog";
import { ExportDialog, OrganizeDialog, ScheduleDialog } from "./OrganizeDialogs";
import { Button, ConfirmDialog, Dialog, IconButton, Input, Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "../ui";

export function useSessionCommands() {
  const { upsertSession, dropSession, openInWorkspace, toast } = useApp();
  return {
    open: (s: Session) => openInWorkspace(s.id),
    resume: async (s: Session) => {
      try {
        const r = await api.sessionResume(s.id);
        upsertSession(r);
        openInWorkspace(r.id);
      } catch (e) {
        toast({ kind: "error", title: "Cannot resume session", body: errorMessage(e) });
      }
    },
    stop: async (s: Session) => {
      try {
        await api.sessionStop(s.id);
      } catch (e) {
        toast({ kind: "error", title: "Cannot stop session", body: errorMessage(e) });
      }
    },
    killOrphan: async (s: Session) => {
      try {
        await api.sessionKillOrphan(s.id);
        upsertSession(await api.sessionGet(s.id));
        toast({ kind: "success", title: "Orphaned process terminated" });
      } catch (e) {
        toast({ kind: "error", title: "Cannot terminate process", body: errorMessage(e) });
      }
    },
    rename: async (s: Session, name: string) => {
      try {
        await api.sessionRename(s.id, name);
        upsertSession({ id: s.id, name: name.trim() });
      } catch (e) {
        toast({ kind: "error", title: "Cannot rename session", body: errorMessage(e) });
      }
    },
    archive: async (s: Session, archived: boolean) => {
      try {
        await api.sessionArchive(s.id, archived);
        upsertSession({ id: s.id, archived });
      } catch (e) {
        toast({ kind: "error", title: "Cannot update session", body: errorMessage(e) });
      }
    },
    remove: async (s: Session) => {
      try {
        await api.sessionDelete(s.id);
        dropSession(s.id);
      } catch (e) {
        toast({ kind: "error", title: "Cannot delete session", body: errorMessage(e) });
      }
    },
  };
}

/** Primary action for a session given its lifecycle. */
export function SessionPrimaryAction({ session, size = "sm" }: { session: Session; size?: "sm" | "md" }) {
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
        <SquareTerminal /> Open
      </Button>
    );
  if (lc === "resumable")
    return (
      <Button size={size} loading={busy} onClick={run(() => cmd.resume(session))}>
        <RotateCcw /> {session.provider === "shell" ? "New shell" : "Resume"}
      </Button>
    );
  if (lc === "orphaned")
    return (
      <Button size={size} variant="outline" loading={busy} onClick={run(() => cmd.killOrphan(session))}>
        <Skull /> Terminate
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
  const [muted, setMuted] = useSessionMute(sessionId);
  return (
    <IconButton
      label={muted ? "Unmute this session's notifications" : "Mute this session's notifications"}
      onClick={() => void setMuted(!muted)}
      className={muted ? "text-warning" : undefined}
      aria-pressed={muted}
    >
      {muted ? <BellOff /> : <Bell />}
    </IconButton>
  );
}

export function SessionMenu({ session }: { session: Session }) {
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [confirm, setConfirm] = useState<null | "stop" | "delete">(null);
  const [renaming, setRenaming] = useState(false);
  const [handoff, setHandoff] = useState(false);
  const [name, setName] = useState(session.name);
  const [muted, setMuted] = useSessionMute(session.id);
  const [dialog, setDialog] = useState<null | "organize" | "schedule" | "export">(null);
  const editors = useEditors();
  const toast = useApp((s) => s.toast);

  return (
    <>
      <Menu>
        <MenuTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="Session actions">
            <MoreHorizontal />
          </Button>
        </MenuTrigger>
        <MenuContent>
          {lc === "live" && (
            <MenuItem onSelect={() => cmd.open(session)}>
              <SquareTerminal /> Open terminal
            </MenuItem>
          )}
          {lc === "resumable" && (
            <MenuItem onSelect={() => void cmd.resume(session)}>
              <Play /> {session.provider === "shell" ? "Open a new shell here" : "Resume"}
            </MenuItem>
          )}
          {lc !== "live" && (
            <MenuItem onSelect={() => cmd.open(session)}>
              <SquareTerminal /> View last output
            </MenuItem>
          )}
          <MenuItem
            onSelect={() => {
              setName(session.name);
              setRenaming(true);
            }}
          >
            <Pencil /> Rename
          </MenuItem>
          <MenuItem onSelect={() => setDialog("organize")}>
            <Tags /> Group, color & pin…
          </MenuItem>
          {lc === "live" && (
            <MenuItem onSelect={() => setDialog("schedule")}>
              <CalendarClock /> Schedule a prompt…
            </MenuItem>
          )}
          <MenuItem onSelect={() => setDialog("export")}>
            <FileDown /> Export (Markdown / PDF)…
          </MenuItem>
          {editors.map((ed) => (
            <MenuItem
              key={ed.id}
              onSelect={() =>
                void api.openInEditor(ed.id, session.worktreePath ?? session.cwd).catch((e) => toast({ kind: "error", title: `Cannot open ${ed.label}`, body: errorMessage(e) }))
              }
            >
              <Code2 /> Open in {ed.label}
            </MenuItem>
          ))}
          <MenuItem
            onSelect={async () => {
              try {
                const t = await api.templateSave({
                  name: session.name.slice(0, 100),
                  provider: session.provider,
                  projectId: session.projectId,
                  sessionName: session.name,
                  initialPrompt: null,
                  groupId: session.groupId,
                });
                toast({ kind: "success", title: "Template saved", body: `“${t.name}” is available in New session.` });
              } catch (e) {
                toast({ kind: "error", title: "Template not saved", body: errorMessage(e) });
              }
            }}
          >
            <LayoutTemplate /> Save as template
          </MenuItem>
          <MenuItem onSelect={() => void setMuted(!muted)}>
            {muted ? <Bell /> : <BellOff />} {muted ? "Unmute notifications" : "Mute notifications"}
          </MenuItem>
          {session.provider !== "shell" && (
            <MenuItem onSelect={() => setHandoff(true)}>
              <ArrowRightLeft /> Hand off to {session.provider === "codex" ? "Claude Code" : "Codex"}…
            </MenuItem>
          )}
          {lc === "orphaned" && (
            <MenuItem onSelect={() => void cmd.killOrphan(session)}>
              <Skull /> Terminate orphaned process
            </MenuItem>
          )}
          <MenuSeparator />
          {lc === "live" ? (
            <MenuItem danger onSelect={() => setConfirm("stop")}>
              <Square /> Stop session
            </MenuItem>
          ) : (
            <>
              <MenuItem onSelect={() => void cmd.archive(session, !session.archived)}>
                {session.archived ? <ArchiveRestore /> : <Archive />} {session.archived ? "Unarchive" : "Archive"}
              </MenuItem>
              <MenuItem danger onSelect={() => setConfirm("delete")}>
                <Trash2 /> Delete record…
              </MenuItem>
            </>
          )}
        </MenuContent>
      </Menu>

      <ConfirmDialog
        open={confirm === "stop"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title="Stop this session?"
        danger
        confirmLabel="Stop session"
        body={
          <>
            The agent process and its child processes will be terminated. Any work in progress in this turn is
            interrupted. The conversation stays resumable through the provider's resume command
            {session.providerSessionId ? "" : " once its session id is known"}.
          </>
        }
        onConfirm={() => cmd.stop(session)}
      />
      <ConfirmDialog
        open={confirm === "delete"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title="Delete session record?"
        danger
        confirmLabel="Delete"
        body="This removes the session and its event history from DevCorePilot only. The provider's own conversation transcript and your files are not touched."
        onConfirm={() => cmd.remove(session)}
      />
      <Dialog
        open={renaming}
        onOpenChange={setRenaming}
        title="Rename session"
        width="max-w-sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setRenaming(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={!name.trim()}
              onClick={async () => {
                await cmd.rename(session, name);
                setRenaming(false);
              }}
            >
              Save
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

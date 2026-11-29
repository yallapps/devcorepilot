import { Columns2, FolderGit2, Grid2x2, ListOrdered, PanelRight, Plus, RotateCcw, Square, SquareTerminal, X } from "lucide-react";
import { Fragment, useEffect, useState } from "react";
import { Group, Panel, Separator } from "react-resizable-panels";
import { ProviderMark, StatusBadge } from "../components/badges";
import { WorktreeDialog } from "../components/git/WorktreeDialog";
import { QueuePanel } from "../components/sessions/QueuePanel";
import { MuteButton, SessionMenu, useSessionCommands } from "../components/sessions/SessionActions";
import { TerminalView } from "../components/terminal/TerminalView";
import { Button, ConfirmDialog, EmptyState, IconButton, Tooltip } from "../components/ui";
import { api } from "../lib/api";
import type { Session } from "../lib/types";
import { cn, samePath, sessionLifecycle } from "../lib/utils";
import { selectSessionsSorted, useApp, type Layout } from "../stores/app";

function PanePicker({ pane }: { pane: number }) {
  const { sessions, openInWorkspace, openNewSession, panes } = useApp();
  const candidates = selectSessionsSorted(sessions).filter((s) => s.live && !panes.includes(s.id)).slice(0, 8);
  return (
    <EmptyState
      icon={<SquareTerminal />}
      title="Empty panel"
      body={candidates.length ? "Open a running session here, or start a new one." : "Start a session to use this panel."}
      action={
        <div className="flex flex-col items-center gap-2">
          {candidates.map((s) => (
            <button key={s.id} onClick={() => openInWorkspace(s.id, pane)} className="flex w-64 items-center gap-2 rounded-md border border-border bg-panel px-2.5 py-1.5 text-left text-xs hover:border-border-strong">
              <ProviderMark provider={s.provider} size={16} />
              <span className="truncate">{s.name}</span>
            </button>
          ))}
          <Button variant="primary" size="sm" onClick={() => openNewSession()}>
            <Plus /> New session
          </Button>
        </div>
      }
    />
  );
}

function NotLive({ session }: { session: Session }) {
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [busy, setBusy] = useState(false);
  return (
    <EmptyState
      icon={<SquareTerminal />}
      title={lc === "orphaned" ? "Orphaned process" : session.status === "failed" ? "Session failed" : "Session ended"}
      body={
        lc === "resumable"
          ? "The process has exited. Resume reopens the conversation through the provider's official resume command (no terminal output was saved for this run)."
          : lc === "orphaned"
            ? "A process from a previous DevCorePilot run may still be alive. Its terminal cannot be re-attached."
            : "No provider session id was captured, so this session can only be inspected."
      }
      action={
        lc === "resumable" ? (
          <Button variant="primary" loading={busy} onClick={async () => { setBusy(true); await cmd.resume(session); setBusy(false); }}>
            <RotateCcw /> {session.provider === "shell" ? "Open a new shell" : "Resume session"}
          </Button>
        ) : lc === "orphaned" ? (
          <Button variant="outline" onClick={() => void cmd.killOrphan(session)}>Terminate process</Button>
        ) : undefined
      }
    />
  );
}

/** Ended session: its last saved terminal output (read-only) under a compact action bar. */
/**
 * End of a session that worked in its own worktree: proposes reviewing and merging its branch
 * (never done automatically — the dialog asks for confirmation at every step).
 */
function WorktreeEndBanner({ session }: { session: Session }) {
  const [state, setState] = useState<{ branch: string | null; dirty: number } | null>(null);
  const [open, setOpen] = useState(false);
  const { projectId, worktreePath } = session;
  useEffect(() => {
    setState(null);
    if (!projectId || !worktreePath) return;
    let cancelled = false;
    api
      .gitOverview(projectId)
      .then((o) => {
        const wt = o.worktrees.find((w) => !w.isMain && samePath(w.path, worktreePath));
        if (!wt || cancelled) return;
        return api.gitOverview(projectId, worktreePath).then((w) => {
          if (!cancelled) setState({ branch: wt.branch, dirty: w.status?.files.length ?? 0 });
        });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [projectId, worktreePath, open]);
  if (!state || !projectId || !worktreePath) return null;
  return (
    <div className="flex shrink-0 items-center gap-2 border-b border-border bg-accent/5 px-3 py-1.5 text-xs text-fg-muted">
      <FolderGit2 className="size-3.5 text-accent" />
      <span>
        This session worked on its own branch <b className="font-mono text-fg">{state.branch ?? "detached"}</b>
        {state.dirty > 0 ? ` — ${state.dirty} uncommitted change${state.dirty === 1 ? "" : "s"}` : ""}.
      </span>
      <Button size="sm" variant="secondary" className="ml-auto" onClick={() => setOpen(true)}>
        Review & merge…
      </Button>
      {open && <WorktreeDialog projectId={projectId} worktree={worktreePath} sessionLive={session.live} onClose={() => setOpen(false)} />}
    </div>
  );
}

function EndedView({ session }: { session: Session }) {
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [hasOutput, setHasOutput] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let cancelled = false;
    api
      .sessionSavedScrollback(session.id)
      .then((b) => !cancelled && setHasOutput(b.byteLength > 0))
      .catch(() => !cancelled && setHasOutput(false));
    return () => {
      cancelled = true;
    };
  }, [session.id]);
  if (hasOutput === null) return null;
  if (!hasOutput || lc === "orphaned") return <NotLive session={session} />;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 items-center gap-3 border-b border-border bg-bg-subtle px-3 py-1.5 text-xs text-fg-muted">
        <span>
          <b className="text-fg">{session.status === "failed" ? "Session failed." : "Session ended."}</b> Last saved output, read-only.
        </span>
        {lc === "resumable" && (
          <Button size="sm" variant="primary" className="ml-auto" loading={busy} onClick={async () => { setBusy(true); await cmd.resume(session); setBusy(false); }}>
            <RotateCcw /> {session.provider === "shell" ? "Open a new shell" : "Resume session"}
          </Button>
        )}
      </div>
      <div className="min-h-0 flex-1">
        <TerminalView sessionId={session.id} live={false} />
      </div>
    </div>
  );
}

function PaneView({ index }: { index: number }) {
  const { panes, sessions, activePane, setActivePane, closePane } = useApp();
  const cmd = useSessionCommands();
  const id = panes[index];
  const session = id ? sessions[id] : undefined;
  const [queueOpen, setQueueOpen] = useState(false);
  const [confirmStop, setConfirmStop] = useState(false);
  const active = activePane === index;

  return (
    <div
      className={cn("flex h-full min-h-0 flex-col bg-[var(--term-bg)]", panes.length > 1 && "ring-1 ring-inset", active && panes.length > 1 ? "ring-accent/40" : "ring-transparent")}
      onMouseDown={() => setActivePane(index)}
    >
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-border bg-bg-subtle px-2.5">
        {session ? (
          <>
            <ProviderMark provider={session.provider} size={16} />
            <span className="truncate text-xs font-medium">{session.name}</span>
            <StatusBadge session={session} />
            <div className="ml-auto flex items-center">
              {session.provider !== "shell" && (
                <IconButton label={queueOpen ? "Hide prompt queue" : "Prompt queue"} onClick={() => setQueueOpen((v) => !v)} className={queueOpen ? "text-accent" : undefined}>
                  <ListOrdered />
                </IconButton>
              )}
              {session.live && (
                <IconButton label="Stop session" onClick={() => setConfirmStop(true)}>
                  <Square />
                </IconButton>
              )}
              <MuteButton sessionId={session.id} />
              <SessionMenu session={session} />
              <IconButton label="Close panel (session keeps running)" onClick={() => closePane(index)}>
                <X />
              </IconButton>
            </div>
          </>
        ) : (
          <span className="text-xs text-fg-subtle">Panel {index + 1}</span>
        )}
      </div>
      <div className="min-h-0 flex-1">
        {!session ? (
          <PanePicker pane={index} />
        ) : session.live ? (
          <Group orientation="vertical">
            <Panel defaultSize="70" minSize="25">
              <TerminalView sessionId={session.id} live={session.live} focused={active} onFocus={() => setActivePane(index)} />
            </Panel>
            {queueOpen && session.provider !== "shell" && (
              <>
                <Separator className="h-1 bg-border transition-colors hover:bg-accent" />
                <Panel defaultSize="30" minSize="15">
                  <QueuePanel session={session} />
                </Panel>
              </>
            )}
          </Group>
        ) : (
          <div className="flex h-full flex-col bg-bg">
            <WorktreeEndBanner session={session} />
            <div className="min-h-0 flex-1">
              <EndedView session={session} />
            </div>
          </div>
        )}
      </div>
      {session && (
        <ConfirmDialog
          open={confirmStop}
          onOpenChange={setConfirmStop}
          title="Stop this session?"
          danger
          confirmLabel="Stop session"
          body="The agent process and its children will be terminated. The conversation remains resumable through the provider."
          onConfirm={() => cmd.stop(session)}
        />
      )}
    </div>
  );
}

const layouts: { id: Layout; icon: React.ReactNode; label: string }[] = [
  { id: "1", icon: <Square />, label: "Single terminal" },
  { id: "2", icon: <Columns2 />, label: "Two panels" },
  { id: "4", icon: <Grid2x2 />, label: "Four panels" },
];

export function WorkspacePage() {
  const { layout, setLayout, toggleRightPanel, rightPanelOpen, openNewSession } = useApp();
  const sep = (o: "h" | "v") => <Separator className={cn("bg-border transition-colors hover:bg-accent", o === "h" ? "w-1" : "h-1")} />;

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <span className="text-[13px] font-semibold">Workspace</span>
        <div className="ml-3 flex items-center rounded-md border border-border bg-panel p-0.5">
          {layouts.map((l) => (
            <Tooltip key={l.id} label={l.label}>
              <button
                aria-label={l.label}
                onClick={() => setLayout(l.id)}
                className={cn("flex size-7 items-center justify-center rounded [&_svg]:size-3.5", layout === l.id ? "bg-hover text-fg" : "text-fg-subtle hover:text-fg")}
              >
                {l.icon}
              </button>
            </Tooltip>
          ))}
        </div>
        <div className="ml-auto flex items-center gap-1">
          <Button size="sm" variant="secondary" onClick={() => openNewSession()}>
            <Plus /> New session
          </Button>
          <IconButton label={rightPanelOpen ? "Hide details panel" : "Show details panel"} onClick={toggleRightPanel}>
            <PanelRight />
          </IconButton>
        </div>
      </div>
      <div className="min-h-0 flex-1">
        {layout === "1" && <PaneView index={0} />}
        {layout === "2" && (
          <Group orientation="horizontal">
            <Panel minSize="20"><PaneView index={0} /></Panel>
            {sep("h")}
            <Panel minSize="20"><PaneView index={1} /></Panel>
          </Group>
        )}
        {layout === "4" && (
          <Group orientation="vertical">
            {[0, 2].map((row, i) => (
              <Fragment key={row}>
                {i > 0 && sep("v")}
                <Panel minSize="20">
                  <Group orientation="horizontal">
                    <Panel minSize="20"><PaneView index={row} /></Panel>
                    {sep("h")}
                    <Panel minSize="20"><PaneView index={row + 1} /></Panel>
                  </Group>
                </Panel>
              </Fragment>
            ))}
          </Group>
        )}
      </div>
    </div>
  );
}

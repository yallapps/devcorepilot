import { Columns2, FolderGit2, Grid2x2, Hand, ListOrdered, PanelRight, Plus, RotateCcw, Square, SquareTerminal, X } from "lucide-react";
import { Fragment, useEffect, useState } from "react";
import { Group, Panel, Separator } from "react-resizable-panels";
import { ProviderMark, StatusBadge, StatusDot } from "../components/badges";
import { runningInOrder, useMode } from "../lib/mode";
import { WorktreeDialog } from "../components/git/WorktreeDialog";
import { QueuePanel } from "../components/sessions/QueuePanel";
import { MuteButton, SessionMenu, useSessionCommands } from "../components/sessions/SessionActions";
import { TerminalView } from "../components/terminal/TerminalView";
import { Button, ConfirmDialog, EmptyState, IconButton, Tooltip } from "../components/ui";
import { tr, useT } from "../i18n";
import { api } from "../lib/api";

/** The Escape key, which interrupts an agent's turn (Claude Code, Codex, Gemini CLI, OpenCode). */
const ESC = "\u001b";
import type { Session } from "../lib/types";
import { cn, samePath, sessionLifecycle } from "../lib/utils";
import { selectSessionsSorted, useApp, type Layout } from "../stores/app";

function PanePicker({ pane }: { pane: number }) {
  const t = useT();
  const { sessions, openInWorkspace, openNewSession, panes } = useApp();
  const candidates = selectSessionsSorted(sessions).filter((s) => s.live && !panes.includes(s.id)).slice(0, 8);
  return (
    <EmptyState
      icon={<SquareTerminal />}
      title={t("pages.workspace.emptyPanel")}
      body={candidates.length ? t("pages.workspace.pickBody") : t("pages.workspace.pickBodyNone")}
      action={
        <div className="flex flex-col items-center gap-2">
          {candidates.map((s) => (
            <button key={s.id} onClick={() => openInWorkspace(s.id, pane)} className="flex w-64 items-center gap-2 rounded-md border border-border bg-panel px-2.5 py-1.5 text-left text-xs hover:border-border-strong">
              <ProviderMark provider={s.provider} size={16} />
              <span className="truncate">{s.name}</span>
            </button>
          ))}
          <Button variant="primary" size="sm" onClick={() => openNewSession()}>
            <Plus /> {t("pages.workspace.newSession")}
          </Button>
        </div>
      }
    />
  );
}

function NotLive({ session }: { session: Session }) {
  const t = useT();
  const cmd = useSessionCommands();
  const lc = sessionLifecycle(session);
  const [busy, setBusy] = useState(false);
  return (
    <EmptyState
      icon={<SquareTerminal />}
      title={lc === "orphaned" ? t("pages.workspace.orphaned") : session.status === "failed" ? t("pages.workspace.failed") : t("pages.workspace.ended")}
      body={
        lc === "resumable"
          ? t("pages.workspace.bodyResumable")
          : lc === "orphaned"
            ? t("pages.workspace.bodyOrphaned")
            : t("pages.workspace.bodyInspect")
      }
      action={
        lc === "resumable" ? (
          <Button variant="primary" loading={busy} onClick={async () => { setBusy(true); await cmd.resume(session); setBusy(false); }}>
            <RotateCcw /> {session.provider === "shell" ? t("pages.workspace.openShell") : t("pages.workspace.resume")}
          </Button>
        ) : lc === "orphaned" ? (
          <Button variant="outline" onClick={() => void cmd.killOrphan(session)}>{t("pages.workspace.terminate")}</Button>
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
  const t = useT();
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
        {t("pages.workspace.worktreeBanner")} <b className="font-mono text-fg">{state.branch ?? t("pages.workspace.detached")}</b>
        {state.dirty > 0 ? t("pages.workspace.uncommitted", { n: state.dirty }) : ""}.
      </span>
      <Button size="sm" variant="secondary" className="ml-auto" onClick={() => setOpen(true)}>
        {t("pages.workspace.reviewMerge")}
      </Button>
      {open && <WorktreeDialog projectId={projectId} worktree={worktreePath} sessionLive={session.live} onClose={() => setOpen(false)} />}
    </div>
  );
}

function EndedView({ session }: { session: Session }) {
  const t = useT();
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
          <b className="text-fg">{session.status === "failed" ? t("pages.workspace.failedLabel") : t("pages.workspace.endedLabel")}</b> {t("pages.workspace.lastOutput")}
        </span>
        {lc === "resumable" && (
          <Button size="sm" variant="primary" className="ml-auto" loading={busy} onClick={async () => { setBusy(true); await cmd.resume(session); setBusy(false); }}>
            <RotateCcw /> {session.provider === "shell" ? t("pages.workspace.openShell") : t("pages.workspace.resume")}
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
  const t = useT();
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
                <IconButton label={queueOpen ? t("pages.workspace.hideQueue") : t("pages.workspace.showQueue")} onClick={() => setQueueOpen((v) => !v)} className={queueOpen ? "text-accent" : undefined}>
                  <ListOrdered />
                </IconButton>
              )}
              {/* Interrupt the agent's turn: the Escape key it documents, sent only on this click. */}
              {session.live && session.provider !== "shell" && session.status === "working" && (
                <IconButton
                  label={t("pages.workspace.interrupt")}
                  onClick={() => void api.terminalWrite(session.id, ESC).catch(() => {})}
                >
                  <Hand />
                </IconButton>
              )}
              {session.live && (
                <IconButton label={t("pages.workspace.stopSession")} onClick={() => setConfirmStop(true)}>
                  <Square />
                </IconButton>
              )}
              <MuteButton sessionId={session.id} />
              <SessionMenu session={session} />
              <IconButton label={t("pages.workspace.closePanel")} onClick={() => closePane(index)}>
                <X />
              </IconButton>
            </div>
          </>
        ) : (
          <span className="text-xs text-fg-subtle">{t("pages.workspace.panelN", { n: index + 1 })}</span>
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
          title={t("pages.workspace.stopTitle")}
          danger
          confirmLabel={t("pages.workspace.stopSession")}
          body={t("pages.workspace.stopBody")}
          onConfirm={() => cmd.stop(session)}
        />
      )}
    </div>
  );
}

/**
 * Running sessions as tabs above the panes (same order and numbers as the sidebar). A click shows
 * the session in the active pane, or focuses the pane that already shows it.
 */
function SessionTabs() {
  const t = useT();
  const { sessions, projects, panes, activePane, openInWorkspace, openNewSession } = useApp();
  const [mode] = useMode();
  const list = runningInOrder(sessions, projects, mode);
  const current = panes[activePane];
  if (list.length === 0) return null;
  return (
    <div role="tablist" aria-label={t("pages.workspace.tabs")} className="flex h-9 shrink-0 items-stretch gap-1 overflow-x-auto border-b border-border bg-bg-subtle px-2 font-mono">
      {list.map((s, i) => {
        const selected = s.id === current;
        const shown = panes.includes(s.id);
        const waiting = s.status === "waiting_for_input";
        return (
          <button
            key={s.id}
            role="tab"
            aria-selected={selected}
            onClick={() => openInWorkspace(s.id)}
            title={i < 9 ? `${s.name} · Alt+${i + 1}` : s.name}
            className={cn(
              "relative my-1 flex max-w-[220px] shrink-0 items-center gap-2 rounded-md border px-2.5 text-[12px] transition-all",
              selected
                ? "border-accent/50 bg-accent-soft text-fg shadow-glow"
                : shown
                  ? "border-border-strong text-fg-muted hover:text-fg"
                  : waiting
                    ? "border-warning/40 text-fg-muted hover:text-fg"
                    : "border-transparent text-fg-subtle hover:bg-hover hover:text-fg",
            )}
          >
            <StatusDot session={s} className={cn(waiting && "animate-ring")} />
            <ProviderMark provider={s.provider} size={14} />
            <span className="truncate font-medium">{s.name}</span>
            {i < 9 && <span className="shrink-0 text-[10px] tabular-nums text-fg-subtle">{i + 1}</span>}
          </button>
        );
      })}
      <Tooltip label={t("pages.workspace.newSession")}>
        <button onClick={() => openNewSession()} aria-label={t("pages.workspace.newSession")} className="my-1 flex w-8 shrink-0 items-center justify-center rounded-md text-fg-subtle hover:bg-hover hover:text-accent [&>svg]:size-4">
          <Plus />
        </button>
      </Tooltip>
    </div>
  );
}

const layouts: { id: Layout; icon: React.ReactNode; label: () => string }[] = [
  { id: "1", icon: <Square />, label: () => tr("pages.workspace.layoutSingle") },
  { id: "2", icon: <Columns2 />, label: () => tr("pages.workspace.layoutTwo") },
  { id: "4", icon: <Grid2x2 />, label: () => tr("pages.workspace.layoutFour") },
];

export function WorkspacePage() {
  const t = useT();
  const { layout, setLayout, toggleRightPanel, rightPanelOpen, openNewSession } = useApp();
  const sep = (o: "h" | "v") => <Separator className={cn("bg-border transition-colors hover:bg-accent", o === "h" ? "w-1" : "h-1")} />;

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
        <span className="text-[13px] font-semibold">{t("pages.workspace.title")}</span>
        <div className="ml-3 flex items-center rounded-md border border-border bg-panel p-0.5">
          {layouts.map((l) => (
            <Tooltip key={l.id} label={l.label()}>
              <button
                aria-label={l.label()}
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
            <Plus /> {t("pages.workspace.newSession")}
          </Button>
          <IconButton label={rightPanelOpen ? t("pages.workspace.hideDetails") : t("pages.workspace.showDetails")} onClick={toggleRightPanel}>
            <PanelRight />
          </IconButton>
        </div>
      </div>
      <SessionTabs />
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

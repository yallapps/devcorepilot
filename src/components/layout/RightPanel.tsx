import { copyText } from "../../lib/clipboard";
import { Brain, Copy, FileDiff, FolderGit2, GitBranch, ListChecks, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, onMemoryUpdated } from "../../lib/api";
import type { AiMemory, GitOverview, Session, SessionEvent } from "../../lib/types";
import { basename, relativeTime } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderLabel, StatusBadge } from "../badges";
import { ChangesDialog } from "../git/ChangesDialog";
import { DiffDialog } from "../git/DiffDialog";
import { WorktreeDialog } from "../git/WorktreeDialog";
import { SessionMenu, SessionPrimaryAction } from "../sessions/SessionActions";
import { Button, EmptyState, IconButton, SectionTitle } from "../ui";

function Row({ label, children, copy }: { label: string; children: React.ReactNode; copy?: string }) {
  return (
    <div className="grid grid-cols-[88px_minmax(0,1fr)] items-start gap-2 py-1 text-xs">
      <span className="text-fg-subtle">{label}</span>
      <span className="flex min-w-0 items-center gap-1 text-fg">
        <span className="selectable truncate">{children}</span>
        {copy && (
          <button aria-label={`Copy ${label}`} className="shrink-0 text-fg-subtle hover:text-fg" onClick={() => void copyText(copy)}>
            <Copy className="size-3" />
          </button>
        )}
      </span>
    </div>
  );
}

const eventLabel: Record<string, string> = {
  started: "Process started",
  resumed: "Resumed via provider",
  resume_requested: "Resume requested",
  shell_restarted: "New shell opened",
  stop_requested: "Stop requested",
  exited: "Process exited",
  spawn_failed: "Failed to start",
  orphan_detected: "Orphaned process detected",
  orphan_terminated: "Orphaned process terminated",
  recovered_after_restart: "Recovered after restart",
  provider_session_id: "Provider session id captured",
  queue_prompt_sent: "Queued prompt sent",
  secrets_injected: "Secrets set from the keychain",
};

function label(kind: string) {
  if (kind.startsWith("agent:")) return kind.slice(6);
  return eventLabel[kind] ?? kind;
}

export function SessionGit({ session }: { session: Session }) {
  const [git, setGit] = useState<GitOverview | null>(null);
  const [diffFile, setDiffFile] = useState<string | null>(null);
  const [changesOpen, setChangesOpen] = useState(false);
  const [worktreeOpen, setWorktreeOpen] = useState(false);
  const load = useCallback(() => {
    if (!session.projectId) return;
    api.gitOverview(session.projectId, session.worktreePath ?? undefined).then(setGit, () => setGit(null));
  }, [session.projectId, session.worktreePath]);
  useEffect(load, [load, session.status]);
  if (!session.projectId || !git) return null;
  if (!git.isRepo) return <div className="text-xs text-fg-subtle">Not a Git repository.</div>;
  const st = git.status!;
  return (
    <div>
      <SectionTitle action={<IconButton label="Refresh Git status" onClick={load}><RefreshCw /></IconButton>}>Git</SectionTitle>
      <div className="mb-2 flex items-center gap-2 text-xs">
        <GitBranch className="size-3.5 text-fg-subtle" />
        <span className="font-medium">{st.branch ?? "detached"}</span>
        {(st.ahead > 0 || st.behind > 0) && (
          <span className="text-fg-subtle">
            ↑{st.ahead} ↓{st.behind}
          </span>
        )}
        <span className="ml-auto text-fg-subtle">{st.clean ? "clean" : `${st.files.length} changed`}</span>
      </div>
      <div className="max-h-56 overflow-y-auto">
        {st.files.slice(0, 200).map((f) => (
          <button
            key={f.path}
            onClick={() => setDiffFile(f.path)}
            className="flex w-full items-center gap-2 rounded px-1 py-0.5 text-left text-xs hover:bg-hover"
            title={f.path}
          >
            <span className="w-3 font-mono text-[10px]" style={{ color: f.kind === "untracked" ? "var(--fg-subtle)" : f.kind === "deleted" ? "var(--danger)" : f.kind === "added" ? "var(--success)" : "var(--warning)" }}>
              {f.kind === "untracked" ? "U" : f.kind[0].toUpperCase()}
            </span>
            <span className="truncate text-fg-muted">{f.path}</span>
            <FileDiff className="ml-auto size-3 shrink-0 text-fg-subtle" />
          </button>
        ))}
      </div>
      <div className="mt-2 flex flex-wrap gap-1.5">
        <Button size="sm" variant="secondary" onClick={() => setChangesOpen(true)}>
          <ListChecks /> Review & commit
        </Button>
        {session.worktreePath && (
          <Button size="sm" variant="secondary" onClick={() => setWorktreeOpen(true)}>
            <FolderGit2 /> Worktree & merge
          </Button>
        )}
      </div>
      {changesOpen && (
        <ChangesDialog projectId={session.projectId} worktree={session.worktreePath ?? undefined} onClose={() => { setChangesOpen(false); load(); }} />
      )}
      {worktreeOpen && session.worktreePath && (
        <WorktreeDialog projectId={session.projectId} worktree={session.worktreePath} sessionLive={session.live} onClose={() => { setWorktreeOpen(false); load(); }} />
      )}
      {diffFile && (
        <DiffDialog projectId={session.projectId} worktree={session.worktreePath ?? undefined} file={diffFile} onClose={() => setDiffFile(null)} />
      )}
    </div>
  );
}

/** The session's AI memory (opt-in). Summarizing sends the conversation to its provider. */
function SessionMemory({ session }: { session: Session }) {
  const { toast, navigate } = useApp();
  const [memory, setMemory] = useState<AiMemory | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const load = () => {
      api.aiMemoryForSession(session.id).then(setMemory, () => {});
      api.aiMemoryStatus().then((s) => setEnabled(s.enabled), () => {});
    };
    load();
    const un = onMemoryUpdated(load);
    return () => void un.then((f) => f());
  }, [session.id]);
  if (!memory && !enabled) return null;
  return (
    <div>
      <SectionTitle
        action={
          enabled && session.providerSessionId ? (
            <Button
              size="sm"
              variant="ghost"
              loading={busy}
              onClick={async () => {
                setBusy(true);
                try {
                  setMemory(await api.aiMemorySummarize(session.id));
                } catch (e) {
                  toast({ kind: "error", title: "No summary", body: errorMessage(e) });
                } finally {
                  setBusy(false);
                }
              }}
            >
              <Brain /> {memory ? "Update" : "Summarize now"}
            </Button>
          ) : undefined
        }
      >
        Memory
      </SectionTitle>
      {memory ? (
        <button className="w-full rounded-md border border-border bg-panel-2 p-2.5 text-left text-xs hover:border-border-strong" onClick={() => navigate({ name: "memory" })}>
          <div className="font-medium text-fg">{memory.title}</div>
          <div className="mt-1 line-clamp-4 text-fg-muted">{memory.summary}</div>
          {memory.items.length > 0 && <div className="mt-1 text-[11px] text-fg-subtle">{memory.items.length} items · open Memory to edit</div>}
        </button>
      ) : (
        <div className="text-xs text-fg-subtle">
          {session.live ? "Summarized when the session ends." : session.providerSessionId ? "No summary yet." : "No provider session id: cannot be summarized."}
        </div>
      )}
    </div>
  );
}

export function SessionDetails({ session }: { session: Session }) {
  const [events, setEvents] = useState<SessionEvent[]>([]);
  const projects = useApp((s) => s.projects);
  const project = projects.find((p) => p.id === session.projectId);
  useEffect(() => {
    api.sessionEvents(session.id, 60).then(setEvents, () => {});
  }, [session.id, session.status, session.lastActivityAt]);

  return (
    <div className="space-y-5">
      <div>
        <div className="mb-2 flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="truncate text-sm font-semibold">{session.name}</div>
            <div className="mt-1 flex items-center gap-2">
              <ProviderLabel provider={session.provider} />
              <StatusBadge session={session} />
            </div>
          </div>
          <SessionMenu session={session} />
        </div>
        <SessionPrimaryAction session={session} />
      </div>

      {session.lastMessage && (
        <div className="rounded-md border border-border bg-panel-2 p-2.5 text-xs leading-relaxed text-fg-muted">
          <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">Last agent message</div>
          <div className="selectable line-clamp-6 whitespace-pre-wrap">{session.lastMessage}</div>
        </div>
      )}

      <div>
        <SectionTitle>Details</SectionTitle>
        <Row label="Project">{project?.name ?? "—"}</Row>
        <Row label="Directory" copy={session.cwd}>{session.cwd}</Row>
        <Row label={session.provider === "shell" ? "Shell" : "Session id"} copy={session.providerSessionId ?? undefined}>
          {session.provider === "shell" ? (session.shell ?? "—") : session.providerSessionId ?? (session.provider === "codex" || session.provider === "opencode" ? "captured after first turn" : session.provider === "gemini" ? "captured at start" : "—")}
        </Row>
        {session.pid != null && <Row label="PID">{session.pid}</Row>}
        <Row label="Created">{new Date(session.createdAt).toLocaleString()}</Row>
        <Row label="Last activity">{relativeTime(session.lastActivityAt)}</Row>
        {session.exitCode != null && <Row label="Exit code">{session.exitCode}</Row>}
        <Row label="Status source">{session.provider === "shell" ? "Process (running / exit code)" : session.statusConfidence === "measured" ? "Provider event (measured)" : "Estimated"}</Row>
      </div>

      {session.provider !== "shell" && <SessionMemory session={session} />}

      <SessionGit session={session} />

      <div>
        <SectionTitle>Activity</SectionTitle>
        {events.length === 0 ? (
          <div className="text-xs text-fg-subtle">No events yet.</div>
        ) : (
          <ol className="relative space-y-2 border-l border-border pl-3">
            {events.map((e) => (
              <li key={e.id} className="text-xs">
                <span className="absolute -left-[3px] mt-1.5 size-1.5 rounded-full bg-border-strong" />
                <div className="flex justify-between gap-2">
                  <span className="text-fg">{label(e.kind)}</span>
                  <span className="shrink-0 text-fg-subtle">{relativeTime(e.createdAt)}</span>
                </div>
                {e.detail && <div className="selectable line-clamp-2 text-fg-subtle">{e.detail}</div>}
              </li>
            ))}
          </ol>
        )}
      </div>
    </div>
  );
}

export function RightPanel() {
  const { selectedSessionId, sessions, rightPanelOpen } = useApp();
  if (!rightPanelOpen) return null;
  const session = selectedSessionId ? sessions[selectedSessionId] : undefined;
  return (
    <aside className="h-full w-[300px] shrink-0 overflow-y-auto border-l border-border bg-bg-subtle px-4 py-4">
      {session ? (
        <SessionDetails session={session} />
      ) : (
        <EmptyState title="No session selected" body="Select a session to see its status, Git changes and activity." />
      )}
      {session && <div className="mt-6 text-[10px] text-fg-subtle">{basename(session.cwd)}</div>}
    </aside>
  );
}

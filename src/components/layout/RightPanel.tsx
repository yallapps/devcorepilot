import { copyText } from "../../lib/clipboard";
import { Brain, Copy, FileDiff, FolderGit2, GitBranch, ListChecks, RefreshCw } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, errorMessage, onMemoryUpdated } from "../../lib/api";
import type { AiMemory, GitOverview, Session, SessionEvent } from "../../lib/types";
import { basename, relativeTime } from "../../lib/utils";
import { useT, type MessageKey, type T, dateLocale } from "../../i18n";
import { useApp } from "../../stores/app";
import { ProviderLabel, StatusBadge } from "../badges";
import { ChangesDialog } from "../git/ChangesDialog";
import { DiffDialog } from "../git/DiffDialog";
import { WorktreeDialog } from "../git/WorktreeDialog";
import { SessionOverlaps } from "../git/Overlaps";
import { ClaudeCard } from "../sessions/ClaudeCard";
import { useLaunchSummary } from "../sessions/ClaudeLaunchOptions";
import { subagentSummary, useSubagents } from "../../lib/subagents";
import { SessionMenu, SessionPrimaryAction } from "../sessions/SessionActions";
import { Button, EmptyState, IconButton, SectionTitle } from "../ui";

function Row({ label, children, copy }: { label: string; children: React.ReactNode; copy?: string }) {
  const t = useT();
  return (
    <div className="grid grid-cols-[88px_minmax(0,1fr)] items-start gap-2 py-1 text-xs">
      <span className="text-fg-subtle">{label}</span>
      <span className="flex min-w-0 items-center gap-1 text-fg">
        <span className="selectable truncate">{children}</span>
        {copy && (
          <button aria-label={t("layout.copyLabel", { label })} className="shrink-0 text-fg-subtle hover:text-fg" onClick={() => void copyText(copy)}>
            <Copy className="size-3" />
          </button>
        )}
      </span>
    </div>
  );
}

const EVENT_KINDS = new Set(["started", "resumed", "resume_requested", "shell_restarted", "stop_requested", "exited", "spawn_failed", "orphan_detected", "orphan_terminated", "recovered_after_restart", "provider_session_id", "queue_prompt_sent", "secrets_injected", "context_high", "interrupt_sent"]);

function label(kind: string, t: T) {
  if (kind.startsWith("agent:")) return kind.slice(6);
  return EVENT_KINDS.has(kind) ? t(`layout.event.${kind}` as MessageKey) : kind;
}

export function SessionGit({ session }: { session: Session }) {
  const t = useT();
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
  if (!git.isRepo) return <div className="text-xs text-fg-subtle">{t("layout.git.notRepo")}</div>;
  const st = git.status!;
  return (
    <div>
      <SectionTitle action={<IconButton label={t("layout.git.refresh")} onClick={load}><RefreshCw /></IconButton>}>Git</SectionTitle>
      <div className="mb-2 flex items-center gap-2 text-xs">
        <GitBranch className="size-3.5 text-fg-subtle" />
        <span className="font-medium">{st.branch ?? t("layout.git.detached")}</span>
        {(st.ahead > 0 || st.behind > 0) && (
          <span className="text-fg-subtle">
            ↑{st.ahead} ↓{st.behind}
          </span>
        )}
        <span className="ml-auto text-fg-subtle">{st.clean ? t("layout.git.clean") : t("layout.git.changed", { n: st.files.length })}</span>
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
          <ListChecks /> {t("layout.git.reviewCommit")}
        </Button>
        {session.worktreePath && (
          <Button size="sm" variant="secondary" onClick={() => setWorktreeOpen(true)}>
            <FolderGit2 /> {t("layout.git.worktreeMerge")}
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
  const t = useT();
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
                  toast({ kind: "error", title: t("layout.mem.noSummary"), body: errorMessage(e) });
                } finally {
                  setBusy(false);
                }
              }}
            >
              <Brain /> {memory ? t("layout.mem.update") : t("layout.mem.summarizeNow")}
            </Button>
          ) : undefined
        }
      >
        {t("layout.memory")}
      </SectionTitle>
      {memory ? (
        <button className="w-full rounded-md border border-border bg-panel-2 p-2.5 text-left text-xs hover:border-border-strong" onClick={() => navigate({ name: "memory" })}>
          <div className="font-medium text-fg">{memory.title}</div>
          <div className="mt-1 line-clamp-4 text-fg-muted">{memory.summary}</div>
          {memory.items.length > 0 && <div className="mt-1 text-[11px] text-fg-subtle">{t("layout.mem.items", { n: memory.items.length })}</div>}
        </button>
      ) : (
        <div className="text-xs text-fg-subtle">
          {session.live ? t("layout.mem.atEnd") : session.providerSessionId ? t("layout.mem.none") : t("layout.mem.noProviderId")}
        </div>
      )}
    </div>
  );
}

export function SessionDetails({ session }: { session: Session }) {
  const t = useT();
  const launchSummary = useLaunchSummary();
  const agents = useSubagents((st) => st.agents[session.id]);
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

      {session.provider === "claude-code" && <ClaudeCard session={session} />}

      {session.lastMessage && (
        <div className="rounded-md border border-border bg-panel-2 p-2.5 text-xs leading-relaxed text-fg-muted">
          <div className="mb-1 text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{t("layout.details.lastMessage")}</div>
          <div className="selectable line-clamp-6 whitespace-pre-wrap">{session.lastMessage}</div>
        </div>
      )}

      <div>
        <SectionTitle>{t("layout.details.title")}</SectionTitle>
        <Row label={t("layout.details.project")}>{project?.name ?? "—"}</Row>
        <Row label={t("layout.details.directory")} copy={session.cwd}>{session.cwd}</Row>
        <Row label={session.provider === "shell" ? t("layout.details.shell") : t("layout.details.sessionId")} copy={session.providerSessionId ?? undefined}>
          {session.provider === "shell" ? (session.shell ?? "—") : session.providerSessionId ?? (session.provider === "codex" || session.provider === "opencode" ? t("layout.details.afterFirstTurn") : session.provider === "gemini" ? t("layout.details.atStart") : "—")}
        </Row>
        {launchSummary(session.launchOptions) && <Row label={t("sessions.launch.title")}>{launchSummary(session.launchOptions)}</Row>}
        {session.live && agents && agents.length > 0 && <Row label={t("layout.details.subagents")}>{subagentSummary(agents)}</Row>}
        {session.pid != null && <Row label="PID">{session.pid}</Row>}
        <Row label={t("layout.details.created")}>{new Date(session.createdAt).toLocaleString(dateLocale())}</Row>
        <Row label={t("layout.details.lastActivity")}>{relativeTime(session.lastActivityAt)}</Row>
        {session.exitCode != null && <Row label={t("layout.details.exitCode")}>{session.exitCode}</Row>}
        <Row label={t("layout.details.statusSource")}>{session.provider === "shell" ? t("layout.details.sourceProcess") : session.statusConfidence === "measured" ? t("layout.details.sourceMeasured") : t("layout.details.sourceEstimated")}</Row>
      </div>

      {session.provider !== "shell" && <SessionMemory session={session} />}

      <SessionGit session={session} />

      <SessionOverlaps session={session} />

      <div>
        <SectionTitle>{t("layout.details.activity")}</SectionTitle>
        {events.length === 0 ? (
          <div className="text-xs text-fg-subtle">{t("layout.details.noEvents")}</div>
        ) : (
          <ol className="relative space-y-2 border-l border-border pl-3">
            {events.map((e) => (
              <li key={e.id} className="text-xs">
                <span className="absolute -left-[3px] mt-1.5 size-1.5 rounded-full bg-border-strong" />
                <div className="flex justify-between gap-2">
                  <span className="text-fg">{label(e.kind, t)}</span>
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
  const t = useT();
  const { selectedSessionId, sessions, rightPanelOpen } = useApp();
  if (!rightPanelOpen) return null;
  const session = selectedSessionId ? sessions[selectedSessionId] : undefined;
  return (
    <aside className="h-full w-[300px] shrink-0 overflow-y-auto border-l border-border bg-bg-subtle px-4 py-4">
      {session ? (
        <SessionDetails session={session} />
      ) : (
        <EmptyState title={t("layout.details.noSession")} body={t("layout.details.noSessionBody")} />
      )}
      {session && <div className="mt-6 text-[10px] text-fg-subtle">{basename(session.cwd)}</div>}
    </aside>
  );
}

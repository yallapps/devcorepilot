import { FolderOpen, GitBranch, Pin } from "lucide-react";
import { useT } from "../../i18n";
import type { Session } from "../../lib/types";
import { basename, cn, relativeTime, SESSION_COLORS } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderMark, StatusBadge } from "../badges";
import { OverlapBadge } from "../git/Overlaps";
import { SessionMenu, SessionPrimaryAction } from "./SessionActions";

export function SessionRow({ session, showProject = true }: { session: Session; showProject?: boolean }) {
  const t = useT();
  const { projects, selectSession, selectedSessionId, openInWorkspace } = useApp();
  const project = projects.find((p) => p.id === session.projectId);
  const selected = selectedSessionId === session.id;
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={() => selectSession(session.id)}
      onDoubleClick={() => session.live && openInWorkspace(session.id)}
      onKeyDown={(e) => e.key === "Enter" && selectSession(session.id)}
      className={cn(
        "group grid grid-cols-[minmax(0,1fr)_auto] items-center gap-4 border-b border-l-[3px] border-b-border px-4 py-2.5 transition-colors last:border-b-0",
        selected ? "bg-accent-soft" : "hover:bg-hover/50",
      )}
      style={{ borderLeftColor: session.color ? SESSION_COLORS[session.color] : "transparent" }}
    >
      <div className="flex min-w-0 items-center gap-3">
        <ProviderMark provider={session.provider} size={22} />
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            {session.pinned && <Pin className="size-3 shrink-0 text-accent" aria-label={t("sessions.card.pinned")} />}
            <span className="truncate text-[13px] font-medium text-fg">{session.name}</span>
            <StatusBadge session={session} />
            <OverlapBadge session={session} />
            {session.archived && <span className="text-[10px] uppercase tracking-wide text-fg-subtle">{t("sessions.card.archived")}</span>}
          </div>
          <div className="mt-0.5 flex min-w-0 items-center gap-3 text-[11px] text-fg-subtle">
            {showProject && (
              <span className="flex min-w-0 items-center gap-1">
                <FolderOpen className="size-3 shrink-0" />
                <span className="truncate">{project?.name ?? basename(session.cwd)}</span>
              </span>
            )}
            {session.worktreePath && (
              <span className="flex items-center gap-1">
                <GitBranch className="size-3" /> {t("sessions.card.worktree")}
              </span>
            )}
            <span>{relativeTime(session.lastActivityAt ?? session.createdAt)}</span>
            {session.lastMessage && <span className="truncate text-fg-muted">— {session.lastMessage}</span>}
          </div>
        </div>
      </div>
      <div className="flex items-center gap-1" onClick={(e) => e.stopPropagation()}>
        <SessionPrimaryAction session={session} />
        <SessionMenu session={session} />
      </div>
    </div>
  );
}

import { AlertTriangle, Files } from "lucide-react";
import { useEffect, useMemo } from "react";
import { tr, useT } from "../../i18n";
import { hasConflict, OVERLAP_EVERY, overlapsFor, projectsToWatch, refreshOverlaps, sideName, useOverlaps, type SessionOverlap } from "../../lib/overlaps";
import type { OverlapSide, Session } from "../../lib/types";
import { cn } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { SectionTitle, Tooltip } from "../ui";

const SHOWN = 8;

function useSessionOverlaps(session: Session): SessionOverlap[] {
  const report = useOverlaps((s) => (session.projectId ? s.reports[session.projectId] : undefined));
  const sessions = useApp((s) => s.sessions);
  return useMemo(() => overlapsFor(session, report, Object.values(sessions)), [session, report, sessions]);
}

function name(side: OverlapSide) {
  return side.isMain ? `${tr("overlaps.mainFolder")} (${sideName(side)})` : sideName(side);
}

/** Small chip on a session row when its folder shares changed files with another folder. */
export function OverlapBadge({ session }: { session: Session }) {
  const t = useT();
  const list = useSessionOverlaps(session);
  if (session.archived || list.length === 0) return null;
  const conflict = list.some(hasConflict);
  const tip = list
    .map((o) => t("overlaps.badgeTip", { n: o.sharedTotal, other: o.sessions.length ? o.sessions.map((s) => s.name).join(", ") : name(o.other), conflict: hasConflict(o) ? 1 : 0 }))
    .join("\n");
  return (
    <Tooltip label={<span className="whitespace-pre-line">{tip}</span>}>
      <span
        className={cn(
          "inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-px text-[10px] font-medium",
          conflict ? "bg-danger/15 text-danger" : "bg-warning/15 text-warning",
        )}
      >
        {conflict ? <AlertTriangle className="size-3" /> : <Files className="size-3" />}
        {conflict ? t("overlaps.badgeConflict") : t("overlaps.badgeShared")}
      </span>
    </Tooltip>
  );
}

function FileList({ files, total }: { files: string[]; total: number }) {
  const t = useT();
  return (
    <ul className="selectable mt-0.5 font-mono text-[11px] text-fg-muted">
      {files.slice(0, SHOWN).map((f) => (
        <li key={f} className="truncate" title={f}>{f}</li>
      ))}
      {total > SHOWN && <li className="text-fg-subtle">{t("overlaps.more", { n: total - SHOWN })}</li>}
    </ul>
  );
}

/** Details panel: what this session's folder shares with the other folders of the project. */
export function SessionOverlaps({ session }: { session: Session }) {
  const t = useT();
  const list = useSessionOverlaps(session);
  const { projectId, status } = session;
  useEffect(() => {
    if (projectId) void refreshOverlaps(projectId);
  }, [projectId, status]);
  if (list.length === 0) return null;
  return (
    <div>
      <SectionTitle>{t("overlaps.title")}</SectionTitle>
      <div className="space-y-2">
        {list.map((o) => {
          const uncommitted = [...new Set([...o.mine.uncommitted, ...o.other.uncommitted])];
          // The prediction covers committed changes only: say so when every shared file is pending.
          const onlyUncommitted = uncommitted.length >= o.sharedTotal;
          return (
            <div
              key={o.other.path}
              className={cn("rounded-md border p-2.5 text-xs", hasConflict(o) ? "border-danger/40 bg-danger/5" : "border-warning/40 bg-warning/5")}
            >
              <div className="font-medium text-fg" title={o.other.path}>{t("overlaps.with", { name: name(o.other) })}</div>
              <div className="text-[11px] text-fg-subtle">
                {o.sessions.length ? t("overlaps.sessionsThere", { names: o.sessions.map((s) => s.name).join(", ") }) : t("overlaps.noSessionThere")}
              </div>
              {o.conflicts === null ? (
                <div className="mt-1.5 text-fg-muted">{t("overlaps.cannotPredict")}</div>
              ) : onlyUncommitted && !hasConflict(o) ? (
                <div className="mt-1.5 text-fg-muted">{t("overlaps.notYetCommitted")}</div>
              ) : hasConflict(o) ? (
                <div className="mt-1.5">
                  <div className="flex items-center gap-1 font-medium text-danger"><AlertTriangle className="size-3" /> {t("overlaps.conflictOn")}</div>
                  <FileList files={o.conflicts} total={o.conflicts.length} />
                </div>
              ) : (
                <div className="mt-1.5 text-fg-muted">{t("overlaps.noConflict")}</div>
              )}
              <div className="mt-1.5 text-fg-muted">{t("overlaps.shared", { n: o.sharedTotal })}</div>
              <FileList files={o.shared} total={o.sharedTotal} />
              {uncommitted.length > 0 && !onlyUncommitted && (
                <div className="mt-1.5 text-[11px] text-fg-subtle">
                  {t("overlaps.uncommitted", { files: uncommitted.slice(0, SHOWN).join(", ") + (uncommitted.length > SHOWN ? " …" : "") })}
                </div>
              )}
            </div>
          );
        })}
        <div className="text-[10px] text-fg-subtle">{t("overlaps.measured")}</div>
      </div>
    </div>
  );
}

/** Predicted conflicts already announced (pair + files), so each one is announced once. */
const announced = new Set<string>();

/**
 * Measures the projects where live sessions work in two or more folders: when a session changes
 * status (a turn ended, it stopped…) and every 30 s. Announces each newly predicted conflict once.
 */
export function OverlapWatcher() {
  const sessions = useApp((s) => s.sessions);
  const toast = useApp((s) => s.toast);
  const reports = useOverlaps((s) => s.reports);
  const list = Object.values(sessions);
  const watched = projectsToWatch(list);
  const key = watched.join(",");
  const signature = list
    .filter((s) => s.live)
    .map((s) => `${s.id}:${s.status}`)
    .sort()
    .join("|");

  useEffect(() => {
    if (key) key.split(",").forEach((p) => void refreshOverlaps(p));
  }, [key, signature]);

  useEffect(() => {
    if (!key) return;
    const id = setInterval(() => key.split(",").forEach((p) => void refreshOverlaps(p, true)), OVERLAP_EVERY);
    return () => clearInterval(id);
  }, [key]);

  useEffect(() => {
    for (const p of watched) {
      for (const o of reports[p]?.overlaps ?? []) {
        if (!hasConflict(o)) continue;
        const id = `${p}|${o.a.path}|${o.b.path}|${o.conflicts!.join(",")}`;
        if (announced.has(id)) continue;
        announced.add(id);
        toast({
          kind: "info",
          title: tr("overlaps.toastTitle", { a: name(o.a), b: name(o.b) }),
          body: tr("overlaps.toastBody", { files: o.conflicts!.slice(0, 3).join(", ") + (o.conflicts!.length > 3 ? " …" : "") }),
        });
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reports, key]);

  return null;
}

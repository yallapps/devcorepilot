// Conflicts between sessions (B.3, TD-032).
//
// Which files two working folders of a project (main folder, worktrees) both changed since their
// common commit, and which of them git predicts as conflicting when their commits are merged.
// Everything comes from git (`git_overlaps`); nothing is read from the terminals and nothing is
// changed. Watched only for projects where live sessions work in at least two different folders.
import { create } from "zustand";
import { api, isTauri } from "./api";
import type { OverlapReport, OverlapSide, Session } from "./types";
import { basename } from "./utils";

/** Re-measure watched projects this often. */
export const OVERLAP_EVERY = 30_000;
/** Minimum gap between two measures of one project (status changes come in bursts). */
const MIN_GAP = 5_000;

export const useOverlaps = create<{ reports: Record<string, OverlapReport> }>(() => ({ reports: {} }));

const inflight = new Set<string>();
const lastRun: Record<string, number> = {};

export async function refreshOverlaps(projectId: string, force = false): Promise<void> {
  if (!isTauri || inflight.has(projectId)) return;
  if (!force && Date.now() - (lastRun[projectId] ?? 0) < MIN_GAP) return;
  inflight.add(projectId);
  lastRun[projectId] = Date.now();
  try {
    const report = await api.gitOverlaps(projectId);
    useOverlaps.setState((s) => ({ reports: { ...s.reports, [projectId]: report } }));
  } catch {
    // Not a repository, git missing, project removed: nothing to show.
    useOverlaps.setState((s) => {
      const { [projectId]: _gone, ...rest } = s.reports;
      return { reports: rest };
    });
  } finally {
    inflight.delete(projectId);
  }
}

const norm = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

/** Folder a session works in: its worktree, else its directory. */
export const sessionFolder = (s: Session) => s.worktreePath ?? s.cwd;

/**
 * The working folder (as listed by git) that contains `dir`: the longest matching path, so a
 * worktree nested in the main folder wins over the main folder.
 */
export function folderOf(dir: string, folders: string[]): string | null {
  const d = norm(dir);
  let best: string | null = null;
  for (const f of folders) {
    const n = norm(f);
    if ((d === n || d.startsWith(n + "/")) && (!best || n.length > norm(best).length)) best = f;
  }
  return best;
}

export interface SessionOverlap {
  mine: OverlapSide;
  other: OverlapSide;
  shared: string[];
  sharedTotal: number;
  conflicts: string[] | null;
  /** Live sessions of the project working in the other folder. */
  sessions: Session[];
}

/** Overlaps between this session's folder and the other folders of its project. */
export function overlapsFor(session: Session, report: OverlapReport | undefined, all: Session[]): SessionOverlap[] {
  if (!report || !session.projectId) return [];
  const folder = folderOf(sessionFolder(session), report.folders);
  if (!folder) return [];
  const out: SessionOverlap[] = [];
  for (const o of report.overlaps) {
    const pair = norm(o.a.path) === norm(folder) ? [o.a, o.b] : norm(o.b.path) === norm(folder) ? [o.b, o.a] : null;
    if (!pair) continue;
    const [mine, other] = pair;
    out.push({
      mine,
      other,
      shared: o.shared,
      sharedTotal: o.sharedTotal,
      conflicts: o.conflicts,
      sessions: all.filter(
        (s) => s.live && s.id !== session.id && s.projectId === session.projectId && folderOf(sessionFolder(s), report.folders) === other.path,
      ),
    });
  }
  // Predicted conflicts first.
  return out.sort((x, y) => (y.conflicts?.length ?? 0) - (x.conflicts?.length ?? 0));
}

export const hasConflict = (o: { conflicts: string[] | null }) => (o.conflicts?.length ?? 0) > 0;

/** Projects where live sessions work in at least two different folders. */
export function projectsToWatch(sessions: Session[]): string[] {
  const folders = new Map<string, Set<string>>();
  for (const s of sessions) {
    if (!s.live || !s.projectId) continue;
    const set = folders.get(s.projectId) ?? new Set<string>();
    set.add(norm(sessionFolder(s)));
    folders.set(s.projectId, set);
  }
  return [...folders].filter(([, f]) => f.size >= 2).map(([p]) => p).sort();
}

/** Short name of a working folder: its branch, else its folder name. */
export const sideName = (s: OverlapSide) => s.branch ?? basename(s.path);

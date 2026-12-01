import { describe, expect, it } from "vitest";
import { folderOf, hasConflict, overlapsFor, projectsToWatch } from "./overlaps";
import type { OverlapReport, Session } from "./types";

const session = (over: Partial<Session>): Session => ({
  id: "s",
  projectId: "p",
  provider: "claude-code",
  name: "s",
  cwd: "C:\\repo",
  providerSessionId: null,
  status: "working",
  statusConfidence: "measured",
  pid: 1,
  exitCode: null,
  lastMessage: null,
  worktreePath: null,
  archived: false,
  createdAt: "",
  startedAt: null,
  endedAt: null,
  lastActivityAt: null,
  groupId: null,
  pinned: false,
  color: null,
  live: true,
  ...over,
});

const report: OverlapReport = {
  folders: ["C:/repo", "C:/repo.worktrees/one", "C:/repo/nested"],
  skipped: 0,
  overlaps: [
    {
      a: { path: "C:/repo", branch: "main", isMain: true, uncommitted: ["a.txt"] },
      b: { path: "C:/repo.worktrees/one", branch: "dcp/one", isMain: false, uncommitted: [] },
      shared: ["a.txt"],
      sharedTotal: 1,
      conflicts: [],
    },
    {
      a: { path: "C:/repo.worktrees/one", branch: "dcp/one", isMain: false, uncommitted: [] },
      b: { path: "C:/repo/nested", branch: "dcp/two", isMain: false, uncommitted: [] },
      shared: ["b.txt", "c.txt"],
      sharedTotal: 2,
      conflicts: ["b.txt"],
    },
  ],
};

describe("overlaps", () => {
  it("finds the folder of a directory, the most specific one first", () => {
    expect(folderOf("C:\\repo\\src", report.folders)).toBe("C:/repo");
    expect(folderOf("C:\\repo\\nested\\x", report.folders)).toBe("C:/repo/nested");
    expect(folderOf("C:\\Repo.worktrees\\one\\", report.folders)).toBe("C:/repo.worktrees/one");
    expect(folderOf("C:\\repository", report.folders)).toBeNull();
  });

  it("lists a session's overlaps with the sessions of the other folder, conflicts first", () => {
    const mine = session({ id: "m", worktreePath: "C:\\repo.worktrees\\one", cwd: "C:\\repo.worktrees\\one" });
    const inMain = session({ id: "x", name: "main agent" });
    const ended = session({ id: "y", live: false });
    const elsewhere = session({ id: "z", projectId: "other" });
    const list = overlapsFor(mine, report, [mine, inMain, ended, elsewhere]);
    expect(list.map((o) => o.other.branch)).toEqual(["dcp/two", "main"]);
    expect(hasConflict(list[0])).toBe(true);
    expect(list[1].sessions.map((s) => s.id)).toEqual(["x"]);
    expect(list[1].mine.path).toBe("C:/repo.worktrees/one");
    expect(overlapsFor(mine, undefined, [])).toEqual([]);
  });

  it("watches projects with live sessions in two different folders only", () => {
    const a = session({ id: "a" });
    const b = session({ id: "b", cwd: "c:/repo/" });
    const c = session({ id: "c", projectId: "q", worktreePath: "C:\\q.worktrees\\x" });
    const d = session({ id: "d", projectId: "q", cwd: "C:\\q" });
    const e = session({ id: "e", projectId: "r", worktreePath: "C:\\r.worktrees\\x", live: false });
    const f = session({ id: "f", projectId: "r", cwd: "C:\\r" });
    expect(projectsToWatch([a, b, c, d, e, f])).toEqual(["q"]);
  });
});

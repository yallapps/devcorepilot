import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GitOverview, MergeInfo } from "../../lib/types";

const overview: GitOverview = {
  isRepo: true,
  branches: [],
  worktrees: [],
  status: {
    branch: "dcp/feature",
    head: "abc",
    upstream: null,
    ahead: 0,
    behind: 0,
    clean: false,
    files: [
      { path: "src/a.ts", origPath: null, staged: "M", unstaged: ".", kind: "modified" },
      { path: "src/b.ts", origPath: null, staged: ".", unstaged: "M", kind: "modified" },
      { path: "notes.md", origPath: null, staged: ".", unstaged: "?", kind: "untracked" },
    ],
  },
};
const info = (over: Partial<MergeInfo> = {}): MergeInfo => ({
  branch: "dcp/feature",
  base: "main",
  ahead: 2,
  behind: 0,
  commits: [{ hash: "h1", short: "h1", author: "a", date: "", subject: "add feature" }],
  stat: " a.ts | 2 +-\n",
  worktreeClean: true,
  worktreeUntracked: 0,
  mainPath: "/repo",
  mainBranch: "main",
  mainClean: true,
  blockers: [],
  predictedConflicts: [],
  ...over,
});

const api = vi.hoisted(() => ({
  gitOverview: vi.fn(),
  gitDiff: vi.fn(() => Promise.resolve("@@ -1 +1 @@\n-old\n+new")),
  gitStage: vi.fn(() => Promise.resolve()),
  gitCommit: vi.fn(() => Promise.resolve("0123456789abcdef")),
  gitDiscard: vi.fn(() => Promise.resolve()),
  gitMergeInfo: vi.fn(),
  gitMerge: vi.fn(),
  gitWorktreeRemove: vi.fn(() => Promise.resolve({ branchDeleted: true, branchMessage: null })),
}));
vi.mock("../../lib/api", () => ({ api, errorMessage: String }));

import { defaultBranch } from "../sessions/NewSessionDialog";
import { TooltipProvider } from "../ui";
import { ChangesDialog } from "./ChangesDialog";
import { WorktreeDialog } from "./WorktreeDialog";

const wrap = (ui: React.ReactNode) => render(<TooltipProvider>{ui}</TooltipProvider>);

describe("ChangesDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.gitOverview.mockResolvedValue(overview);
  });

  it("stages a file only when its box is ticked", async () => {
    wrap(<ChangesDialog projectId="p" worktree="/wt" onClose={() => {}} />);
    fireEvent.click(await screen.findByLabelText("Stage src/b.ts"));
    await waitFor(() => expect(api.gitStage).toHaveBeenCalledWith("p", ["src/b.ts"], true, "/wt"));
    fireEvent.click(screen.getByLabelText("Stage src/a.ts"));
    await waitFor(() => expect(api.gitStage).toHaveBeenCalledWith("p", ["src/a.ts"], false, "/wt"));
  });

  it("commits only after a confirmation listing the staged files", async () => {
    wrap(<ChangesDialog projectId="p" worktree="/wt" onClose={() => {}} />);
    const commit = await screen.findByRole("button", { name: /Commit 1 file/ });
    expect(commit).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Commit message"), { target: { value: "Add feature" } });
    fireEvent.click(commit);
    expect(api.gitCommit).not.toHaveBeenCalled();
    expect(await screen.findByRole("dialog", { name: "Commit on dcp/feature?" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Commit" }));
    await waitFor(() => expect(api.gitCommit).toHaveBeenCalledWith("p", "Add feature", "/wt"));
  });

  it("offers discard for tracked files only, behind a confirmation", async () => {
    wrap(<ChangesDialog projectId="p" worktree="/wt" onClose={() => {}} />);
    await screen.findByLabelText("Stage notes.md");
    expect(screen.queryByLabelText("Discard changes to notes.md")).toBeNull();
    fireEvent.click(screen.getByLabelText("Discard changes to src/b.ts"));
    expect(api.gitDiscard).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: "Discard" }));
    await waitFor(() => expect(api.gitDiscard).toHaveBeenCalledWith("p", "src/b.ts", "/wt"));
  });
});

describe("WorktreeDialog", () => {
  beforeEach(() => vi.clearAllMocks());

  it("blocks the merge while git reports a blocker", async () => {
    api.gitMergeInfo.mockResolvedValue(info({ blockers: ["The worktree has uncommitted changes"] }));
    wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive={false} onClose={() => {}} />);
    expect(await screen.findByText("The worktree has uncommitted changes.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Merge into main/ })).toBeDisabled();
  });

  it("merges after confirmation and reports a conflict without changing anything", async () => {
    api.gitMergeInfo.mockResolvedValue(info());
    api.gitMerge.mockResolvedValue({ result: "conflict", files: ["src/a.ts"], message: "CONFLICT" });
    wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive={false} onClose={() => {}} />);
    fireEvent.click(await screen.findByRole("button", { name: /Merge into main/ }));
    expect(api.gitMerge).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: "Merge" }));
    await waitFor(() => expect(api.gitMerge).toHaveBeenCalledWith("p", "/wt", "dcp/feature", "main"));
    expect(await screen.findByRole("alert")).toHaveTextContent(/main is unchanged/);
    expect(screen.getByRole("alert")).toHaveTextContent("src/a.ts");
  });

  it("shows git's predicted conflicts before anything is merged", async () => {
    api.gitMergeInfo.mockResolvedValue(info({ predictedConflicts: ["src/a.ts"] }));
    wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive={false} onClose={() => {}} />);
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/predicts a conflict on these files/);
    expect(alert).toHaveTextContent("src/a.ts");
    expect(api.gitMerge).not.toHaveBeenCalled();
  });

  it("says when git predicts a clean merge, and says nothing when git cannot tell", async () => {
    api.gitMergeInfo.mockResolvedValue(info());
    const { unmount } = wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive={false} onClose={() => {}} />);
    expect(await screen.findByText(/predicts this merge without conflict/)).toBeInTheDocument();
    unmount();
    api.gitMergeInfo.mockResolvedValue(info({ predictedConflicts: null }));
    wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive={false} onClose={() => {}} />);
    await screen.findByRole("button", { name: /Merge into main/ });
    expect(screen.queryByText(/predicts/)).toBeNull();
  });

  it("does not remove the worktree of a running session", async () => {
    api.gitMergeInfo.mockResolvedValue(info());
    wrap(<WorktreeDialog projectId="p" worktree="/wt" sessionLive onClose={() => {}} />);
    expect(await screen.findByRole("button", { name: /Remove worktree/ })).toBeDisabled();
  });
});

describe("defaultBranch", () => {
  it("derives a safe branch name", () => {
    expect(defaultBranch("Refonte é Login!")).toBe("dcp/refonte-e-login");
    expect(defaultBranch("", new Date(2026, 10, 29, 9, 5))).toBe("dcp/session-20261129-0905");
  });
});

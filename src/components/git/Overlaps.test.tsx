import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { OverlapReport, Session } from "../../lib/types";

vi.mock("../../lib/api", () => ({ api: { gitOverlaps: vi.fn() }, isTauri: false, errorMessage: String }));

import { useOverlaps } from "../../lib/overlaps";
import { useApp } from "../../stores/app";
import { TooltipProvider } from "../ui";
import { OverlapBadge, SessionOverlaps } from "./Overlaps";

const base: Session = {
  id: "me",
  projectId: "p",
  provider: "claude-code",
  name: "Auth agent",
  cwd: "/r.wt/auth",
  providerSessionId: null,
  status: "working",
  statusConfidence: "measured",
  pid: 1,
  exitCode: null,
  lastMessage: null,
  worktreePath: "/r.wt/auth",
  archived: false,
  createdAt: "",
  startedAt: null,
  endedAt: null,
  lastActivityAt: null,
  groupId: null,
  pinned: false,
  color: null,
  live: true,
};
const other: Session = { ...base, id: "o", name: "API agent", cwd: "/r.wt/api", worktreePath: "/r.wt/api" };

const report = (conflicts: string[] | null, uncommitted: string[]): OverlapReport => ({
  folders: ["/r", "/r.wt/auth", "/r.wt/api"],
  skipped: 0,
  overlaps: [
    {
      a: { path: "/r.wt/auth", branch: "dcp/auth", isMain: false, uncommitted },
      b: { path: "/r.wt/api", branch: "dcp/api", isMain: false, uncommitted: [] },
      shared: ["a.txt"],
      sharedTotal: 1,
      conflicts,
    },
  ],
});

const show = (r: OverlapReport) => {
  act(() => {
    useApp.setState({ sessions: { me: base, o: other } });
    useOverlaps.setState({ reports: { p: r } });
  });
  return render(
    <TooltipProvider>
      <OverlapBadge session={base} />
      <SessionOverlaps session={base} />
    </TooltipProvider>,
  );
};

describe("Overlaps", () => {
  beforeEach(() => useOverlaps.setState({ reports: {} }));

  it("shows git's predicted conflict and the sessions of the other folder", () => {
    show(report(["a.txt"], []));
    expect(screen.getByText("Conflict ahead")).toBeInTheDocument();
    expect(screen.getByText("With dcp/api")).toBeInTheDocument();
    expect(screen.getByText("Sessions there: API agent")).toBeInTheDocument();
    expect(screen.getByText("Git predicts a conflict on:")).toBeInTheDocument();
  });

  it("does not claim a clean merge while the shared changes are not committed", () => {
    show(report([], ["a.txt"]));
    expect(screen.getByText("Shared files")).toBeInTheDocument();
    expect(screen.getByText(/git can predict a conflict once these changes are committed/)).toBeInTheDocument();
    expect(screen.queryByText(/without conflict/)).toBeNull();
  });

  it("says when git merges the commits cleanly, and when it cannot tell", () => {
    const { unmount } = show(report([], []));
    expect(screen.getByText("Git merges their commits without conflict.")).toBeInTheDocument();
    unmount();
    show(report(null, []));
    expect(screen.getByText(/cannot predict conflicts/)).toBeInTheDocument();
  });

  it("shows nothing without an overlap", () => {
    const { container } = show({ folders: ["/r"], skipped: 0, overlaps: [] });
    expect(container.textContent).toBe("");
  });
});

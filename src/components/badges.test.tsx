import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Session } from "../lib/types";
import { StatusBadge } from "./badges";
import { TooltipProvider } from "./ui";

const s = (p: Partial<Session>): Session => ({
  id: "00000000-0000-4000-8000-000000000001",
  projectId: null,
  provider: "codex",
  name: "n",
  cwd: "/p",
  providerSessionId: null,
  status: "working",
  statusConfidence: "measured",
  pid: 1,
  exitCode: null,
  lastMessage: null,
  worktreePath: null,
  archived: false,
  createdAt: "2026-11-28T10:00:00Z",
  startedAt: "2026-11-28T10:00:00Z",
  endedAt: null,
  lastActivityAt: null,
  groupId: null,
  pinned: false,
  color: null,
  live: true,
  ...p,
});

const renderBadge = (session: Session) =>
  render(
    <TooltipProvider>
      <StatusBadge session={session} />
    </TooltipProvider>,
  );

describe("StatusBadge", () => {
  it("marks estimated statuses explicitly", () => {
    renderBadge(s({ statusConfidence: "estimated" }));
    expect(screen.getByText("Working")).toBeInTheDocument();
    expect(screen.getByText("· est.")).toBeInTheDocument();
  });
  it("shows measured statuses without the estimate marker", () => {
    renderBadge(s({ status: "waiting_for_input" }));
    expect(screen.getByText("Needs input")).toBeInTheDocument();
    expect(screen.queryByText("· est.")).toBeNull();
  });
  it("labels stopped sessions by what can be done with them", () => {
    renderBadge(s({ live: false, pid: null, endedAt: "2026-11-28T11:00:00Z", status: "stopped", providerSessionId: "t1" }));
    expect(screen.getByText("Resumable")).toBeInTheDocument();
  });
  it("flags orphaned processes", () => {
    renderBadge(s({ live: false, pid: 77, status: "unknown" }));
    expect(screen.getByText("Orphaned")).toBeInTheDocument();
  });
});

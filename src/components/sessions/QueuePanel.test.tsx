import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { QueueItem, Session } from "../../lib/types";

const items: QueueItem[] = [
  { id: "q1", sessionId: "s", body: "flagged prompt", position: 0, status: "pending", createdAt: "", sentAt: null, autoDeliver: true },
  { id: "q2", sessionId: "s", body: "manual prompt", position: 1, status: "pending", createdAt: "", sentAt: null, autoDeliver: false },
];
vi.mock("../../lib/api", () => ({
  api: { queueList: vi.fn(() => Promise.resolve(items)), settingSet: vi.fn(() => Promise.resolve()) },
  errorMessage: String,
  onSessionUpdated: vi.fn(() => Promise.resolve(() => {})),
}));

import { useApp } from "../../stores/app";
import { TooltipProvider } from "../ui";
import { QueuePanel } from "./QueuePanel";

const session = (provider: Session["provider"]): Session => ({
  id: "s", projectId: null, provider, name: "n", cwd: "/p", providerSessionId: "x", status: "ready", statusConfidence: "measured",
  pid: 1, exitCode: null, lastMessage: null, worktreePath: null, archived: false, createdAt: "", startedAt: "", endedAt: null,
  lastActivityAt: null, groupId: null, pinned: false, color: null, live: true,
});

describe("QueuePanel", () => {
  beforeEach(() => useApp.setState({ settings: {}, quota: null }));

  it("offers turn-end delivery for Claude Code and marks flagged prompts", async () => {
    render(<TooltipProvider><QueuePanel session={session("claude-code")} /></TooltipProvider>);
    expect(await screen.findByText("flagged prompt")).toBeInTheDocument();
    expect(screen.getAllByText("turn end")).toHaveLength(1);
    expect(screen.getByRole("switch")).not.toBeDisabled();
    expect(screen.getByRole("button", { name: /Type next now/i })).toBeInTheDocument();
  });

  it("does not offer it for Codex (no documented turn-end hook)", async () => {
    render(<TooltipProvider><QueuePanel session={session("codex")} /></TooltipProvider>);
    expect(await screen.findByText("manual prompt")).toBeInTheDocument();
    expect(screen.getByRole("switch")).toBeDisabled();
    expect(screen.queryByText("turn end")).toBeNull();
  });
});

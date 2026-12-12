import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { Session } from "../../lib/types";

const { sessionSetPinned, writeText } = vi.hoisted(() => ({
  sessionSetPinned: vi.fn((id: string, pinned: boolean) => Promise.resolve({ id, pinned })),
  writeText: vi.fn(() => Promise.resolve()),
}));
vi.mock("../../lib/api", () => ({
  api: { sessionSetPinned, editorsList: () => Promise.resolve([]) },
  errorMessage: (e: unknown) => String(e),
}));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText, readText: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn(() => Promise.resolve()) }));

import { TooltipProvider } from "../ui";
import { SessionMenu } from "./SessionActions";

const session: Session = {
  id: "s-1",
  projectId: null,
  provider: "claude-code",
  name: "api refactor",
  cwd: "C:/Dev/App",
  providerSessionId: "conv-42",
  status: "ready",
  statusConfidence: "measured",
  pid: 1,
  exitCode: null,
  lastMessage: null,
  worktreePath: null,
  archived: false,
  createdAt: "2026-12-12T10:00:00Z",
  startedAt: "2026-12-12T10:00:00Z",
  endedAt: null,
  lastActivityAt: null,
  groupId: null,
  pinned: false,
  color: null,
  live: true,
};

describe("SessionMenu on a row", () => {
  it("opens every session action on a right-click of the row", async () => {
    render(
      <TooltipProvider>
        <SessionMenu session={session}>
          <button>api refactor</button>
        </SessionMenu>
      </TooltipProvider>,
    );
    fireEvent.contextMenu(screen.getByRole("button", { name: "api refactor" }));
    for (const name of [/Open terminal/, /Rename/, /Pin to the top/, /Show folder/, /Copy folder path/, /Copy conversation ID/, /Stop session/]) {
      expect(await screen.findByRole("menuitem", { name })).toBeInTheDocument();
    }
    fireEvent.click(screen.getByRole("menuitem", { name: /Pin to the top/ }));
    await waitFor(() => expect(sessionSetPinned).toHaveBeenCalledWith("s-1", true));
  });

  it("copies the conversation ID", async () => {
    render(
      <TooltipProvider>
        <SessionMenu session={session}>
          <button>api refactor</button>
        </SessionMenu>
      </TooltipProvider>,
    );
    fireEvent.contextMenu(screen.getByRole("button", { name: "api refactor" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: /Copy conversation ID/ }));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("conv-42"));
  });
});

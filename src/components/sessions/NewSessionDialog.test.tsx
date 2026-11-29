import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  shellsList: vi.fn(() =>
    Promise.resolve([
      { id: "powershell", label: "Windows PowerShell", program: "p", args: [], default: true },
      { id: "cmd", label: "Command Prompt", program: "c", args: [], default: false },
    ]),
  ),
  gitOverview: vi.fn(() => Promise.resolve({ isRepo: false, status: null, branches: [], worktrees: [] })),
  templatesList: vi.fn(() => Promise.resolve([])),
  secretsList: vi.fn(() => Promise.resolve([])),
  aiMemoryPreview: vi.fn(() => Promise.resolve(null)),
  sessionCreate: vi.fn(() => Promise.resolve({ id: "s1" })),
}));
vi.mock("../../lib/api", () => ({ api, errorMessage: String, isTauri: true }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { useApp } from "../../stores/app";
import { TooltipProvider } from "../ui";
import { NewSessionDialog } from "./NewSessionDialog";

describe("NewSessionDialog — terminal", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useApp.setState({
      newSessionOpen: true,
      newSessionDefaults: {},
      projects: [{ id: "p1", name: "Demo", path: "C:/demo" } as never],
      detections: {},
      sessions: {},
      upsertSession: vi.fn(),
      openInWorkspace: vi.fn(),
      closeNewSession: vi.fn(),
    });
  });

  it("offers every agent and starts Gemini CLI with its prompt, without memory text", async () => {
    render(<TooltipProvider><NewSessionDialog /></TooltipProvider>);
    for (const label of ["Claude Code", "Codex", "Gemini CLI", "OpenCode", "Terminal"]) {
      expect(await screen.findByRole("button", { name: new RegExp(label) })).toBeTruthy();
    }
    fireEvent.click(screen.getByRole("button", { name: /Gemini CLI/ }));
    fireEvent.change(screen.getByPlaceholderText("What should the agent work on?"), { target: { value: "fix the build" } });
    fireEvent.click(screen.getByRole("button", { name: /Launch Gemini/ }));
    await waitFor(() =>
      expect(api.sessionCreate).toHaveBeenCalledWith(
        expect.objectContaining({ provider: "gemini", initialPrompt: "fix the build", includeMemory: false }),
      ),
    );
  });

  it("starts the chosen shell, without prompt or memory", async () => {
    render(<TooltipProvider><NewSessionDialog /></TooltipProvider>);
    fireEvent.click(await screen.findByRole("button", { name: /Terminal/ }));
    const shell = await screen.findByLabelText("Shell");
    await waitFor(() => expect((shell as HTMLSelectElement).value).toBe("powershell"));
    expect(screen.queryByPlaceholderText("What should the agent work on?")).toBeNull();
    fireEvent.change(shell, { target: { value: "cmd" } });
    fireEvent.click(screen.getByRole("button", { name: /Launch Terminal/ }));
    await waitFor(() =>
      expect(api.sessionCreate).toHaveBeenCalledWith(
        expect.objectContaining({ provider: "shell", shell: "cmd", initialPrompt: undefined, includeMemory: false, projectId: "p1" }),
      ),
    );
  });
});

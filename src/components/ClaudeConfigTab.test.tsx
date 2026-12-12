import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  projectClaudeConfig: vi.fn(() =>
    Promise.resolve({
      memoryFiles: [{ path: "CLAUDE.md", bytes: 120 }],
      commands: [{ name: "review", path: ".claude/commands/review.md", description: "Review the diff" }],
      skills: [],
      agents: [],
      mcpServers: [{ name: "github", transport: "stdio" }],
      settingsFiles: [],
      user: { commands: 2, skills: 1, agents: 0, memoryFile: true },
    }),
  ),
  editorsList: vi.fn(() => Promise.resolve([{ id: "code", label: "VS Code" }])),
  openInEditor: vi.fn(() => Promise.resolve()),
}));
vi.mock("../lib/api", () => ({ api, errorMessage: String, isTauri: true }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn(() => Promise.resolve()) }));

import { TooltipProvider } from "./ui";
import { ClaudeConfigTab } from "./ClaudeConfigTab";

describe("ClaudeConfigTab", () => {
  it("lists the project's Claude configuration and opens a file in the editor", async () => {
    render(<TooltipProvider><ClaudeConfigTab project={{ id: "p1", name: "App", path: "C:/Dev/App" } as never} /></TooltipProvider>);
    expect(await screen.findByText("/review")).toBeInTheDocument();
    expect(screen.getByText("Review the diff")).toBeInTheDocument();
    expect(screen.getByText("github")).toBeInTheDocument();
    expect(screen.getByText(/commands: 2 · skills: 1/)).toBeInTheDocument();
    const openButtons = await screen.findAllByRole("button", { name: "Open in VS Code" });
    fireEvent.click(openButtons[1]);
    await waitFor(() => expect(api.openInEditor).toHaveBeenCalledWith("code", "C:/Dev/App/.claude/commands/review.md"));
  });
});

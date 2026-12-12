import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { ExternalSession } from "../../lib/types";

const sessions: ExternalSession[] = [
  {
    provider: "claude-code", providerSessionId: "aaaa-1", cwd: "C:\\Dev\\App", title: "App", firstPrompt: null,
    updatedAt: new Date().toISOString(), active: true, pid: 4242, kind: "interactive", status: "idle",
    confidence: "documented", source: "claude agents --json", projectId: null, launcher: "Claude Sessions",
  },
  {
    provider: "codex", providerSessionId: "019a-2", cwd: "/repo", title: null, firstPrompt: "fix the build",
    updatedAt: new Date().toISOString(), active: false, pid: null, kind: null, status: null,
    confidence: "best-effort", source: "Codex rollout file", projectId: null, launcher: null,
  },
  {
    provider: "gemini", providerSessionId: "", cwd: "C:\\Dev\\Api", title: null, firstPrompt: null,
    updatedAt: new Date().toISOString(), active: true, pid: 5151, kind: "process", status: null,
    confidence: "process", source: "process list", projectId: null, launcher: "Windows Terminal",
  },
];

vi.mock("../../lib/api", () => ({
  api: {
    externalSessionsList: vi.fn(() => Promise.resolve({ sessions, warnings: ["Claude Code running sessions unavailable: x"] })),
    externalSessionOpen: vi.fn(),
  },
  errorMessage: (e: unknown) => String(e),
}));

import { TooltipProvider } from "../ui";
import { ExternalSessions } from "./ExternalSessions";

describe("ExternalSessions", () => {
  it("lists outside conversations on demand, flags best-effort ones and never offers a plain resume of a running one", async () => {
    render(
      <TooltipProvider>
        <ExternalSessions />
      </TooltipProvider>,
    );
    expect(screen.queryByText("App")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Outside DevCorePilot/i }));
    expect(await screen.findByText("App")).toBeInTheDocument();
    expect(screen.getByText(/running elsewhere · idle/i)).toBeInTheDocument();
    expect(screen.getByText("fix the build")).toBeInTheDocument();
    expect(screen.getAllByText("best effort")).toHaveLength(1);
    expect(screen.getByText(/running sessions unavailable/i)).toBeInTheDocument();
    // Running elsewhere: take over (confirmed) or copy — not resume.
    expect(screen.getAllByRole("button", { name: /Take over/i })).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: /^Resume$/i })).toHaveLength(1);
    expect(screen.getAllByRole("button", { name: /Copy/i })).toHaveLength(2);
    // Seen only as a process (no session id on its command line): named after its folder, its
    // launcher shown, status unknown, nothing offered to resume or copy.
    expect(screen.getByText("Api")).toBeInTheDocument();
    expect(screen.getByText("started by Windows Terminal")).toBeInTheDocument();
    expect(screen.getByText("started by Claude Sessions")).toBeInTheDocument();
    expect(screen.getByText(/running elsewhere · status unknown/i)).toBeInTheDocument();
    expect(screen.getByText("process")).toBeInTheDocument();
    expect(screen.getByText("PID 5151")).toBeInTheDocument();
  });
});

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ExternalSession } from "../../lib/types";

const api = vi.hoisted(() => ({
  projectAdd: vi.fn(() => Promise.resolve({ id: "p9", name: "Api", path: "C:\\Dev\\Api" })),
  externalSessionOpen: vi.fn(() =>
    Promise.resolve({ id: "new-1", pid: 77, endedAt: null, name: "App (copy)", provider: "claude-code" }),
  ),
}));
vi.mock("../../lib/api", () => ({ api, errorMessage: String, isTauri: true }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn(() => Promise.resolve()) }));

import { useApp } from "../../stores/app";
import { TooltipProvider } from "../ui";
import { ExternalSessionDialog } from "./ExternalSessionDialog";

const claude: ExternalSession = {
  provider: "claude-code", providerSessionId: "aa629967-8d85-42fe-8004-78a6ff9b31ea", cwd: "C:\\Dev\\App", title: "App",
  firstPrompt: null, updatedAt: new Date().toISOString(), active: true, pid: 4242, kind: "interactive", status: "idle",
  confidence: "documented", source: "claude agents --json", projectId: "p1", launcher: "Claude Sessions",
};
const opencode: ExternalSession = {
  ...claude, provider: "opencode", providerSessionId: "", title: null, status: null, kind: "process", confidence: "process",
  source: "process list", projectId: null, launcher: "Windows PowerShell", pid: 5151, cwd: "C:\\Dev\\Api",
};

const show = (s: ExternalSession, onClose = vi.fn()) =>
  render(
    <TooltipProvider>
      <ExternalSessionDialog session={s} onClose={onClose} />
    </TooltipProvider>,
  );

describe("ExternalSessionDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useApp.setState({ upsertSession: vi.fn(), openInWorkspace: vi.fn(), openNewSession: vi.fn(), upsertProject: vi.fn(), toast: vi.fn(), projects: [] });
  });

  it("opens a copy of a Claude session running elsewhere straight in the workspace", async () => {
    const onClose = vi.fn();
    show(claude, onClose);
    expect(screen.getByText("Claude Sessions")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Resume here/ })).toBeNull();
    expect(screen.getByRole("button", { name: /Take over here/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Open a copy here/ }));
    await waitFor(() => expect(api.externalSessionOpen).toHaveBeenCalledWith(expect.objectContaining({ fork: true, takeOver: false, providerSessionId: claude.providerSessionId })));
    await waitFor(() => expect(useApp.getState().openInWorkspace).toHaveBeenCalledWith("new-1"));
    expect(onClose).toHaveBeenCalled();
  });

  it("only takes a running Claude session over after a confirmation", async () => {
    show(claude);
    fireEvent.click(screen.getByRole("button", { name: /Take over here/ }));
    expect(api.externalSessionOpen).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole("button", { name: /Stop it there & resume here/ }));
    await waitFor(() => expect(api.externalSessionOpen).toHaveBeenCalledWith(expect.objectContaining({ fork: false, takeOver: true })));
  });

  it("offers no resume for a process without session id; a new session there adds the folder as a project", async () => {
    show(opencode);
    expect(screen.queryByRole("button", { name: /Open a copy here/ })).toBeNull();
    expect(screen.getByText(/session id is not on its command line/)).toBeInTheDocument();
    expect(screen.getByText("Windows PowerShell")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /New session in this folder/ }));
    await waitFor(() => expect(api.projectAdd).toHaveBeenCalledWith("C:\\Dev\\Api"));
    await waitFor(() => expect(useApp.getState().openNewSession).toHaveBeenCalledWith({ provider: "opencode", projectId: "p9" }));
  });
});

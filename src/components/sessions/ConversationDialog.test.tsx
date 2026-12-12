import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Conversation } from "../../lib/types";

const measured: Conversation = {
  turns: [
    { prompt: "fix the tests", tools: ["Edit — src/a.rs", "Bash — cargo test"], answer: "Tests pass.", at: "2026-12-12T10:00:00Z" },
    { prompt: "now update the changelog", tools: [], answer: null, at: "2026-12-12T10:05:00Z" },
  ],
  source: "events",
  measured: true,
  transcriptAvailable: true,
  truncated: false,
};
const full: Conversation = {
  turns: [{ prompt: "older question from before", tools: [], answer: "older answer", at: null }, ...measured.turns],
  source: "transcript",
  measured: false,
  transcriptAvailable: true,
  truncated: false,
};
const api = vi.hoisted(() => ({
  sessionConversation: vi.fn(),
  externalConversation: vi.fn(),
}));
vi.mock("../../lib/api", () => ({ api, errorMessage: String, isTauri: true }));

import { TooltipProvider } from "../ui";
import { ConversationDialog } from "./ConversationDialog";

describe("ConversationDialog", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.sessionConversation.mockImplementation((_id: string, f: boolean) => Promise.resolve(f ? full : measured));
    api.externalConversation.mockResolvedValue(full);
  });

  it("shows measured turns, marks the latest, searches, and offers the whole conversation as estimated", async () => {
    render(<TooltipProvider><ConversationDialog target={{ sessionId: "s1" }} title="App" onClose={vi.fn()} /></TooltipProvider>);
    expect(await screen.findByText("fix the tests")).toBeInTheDocument();
    expect(screen.getByText("Measured")).toBeInTheDocument();
    expect(screen.getByText("Bash — cargo test")).toBeInTheDocument();
    expect(screen.getByText("latest")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Search the conversation"), { target: { value: "changelog" } });
    expect(screen.getByText("1 turn found")).toBeInTheDocument();
    expect(screen.queryByText("fix the tests")).toBeNull();
    fireEvent.change(screen.getByLabelText("Search the conversation"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: /Whole conversation \(estimated\)/ }));
    await waitFor(() => expect(api.sessionConversation).toHaveBeenLastCalledWith("s1", true));
    expect(await screen.findByText("older question from before")).toBeInTheDocument();
    expect(screen.getByText("Estimated")).toBeInTheDocument();
  });

  it("reads a conversation started elsewhere from Claude's file, flagged estimated", async () => {
    render(
      <TooltipProvider>
        <ConversationDialog target={{ provider: "claude-code", providerSessionId: "aa629967-8d85-42fe-8004-78a6ff9b31ea" }} title="Ext" onClose={vi.fn()} />
      </TooltipProvider>,
    );
    expect(await screen.findByText("older answer")).toBeInTheDocument();
    expect(api.externalConversation).toHaveBeenCalledWith("claude-code", "aa629967-8d85-42fe-8004-78a6ff9b31ea");
    expect(screen.getByText("Estimated")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Measured turns only/ })).toBeNull();
  });
});

describe("ConversationDialog — copy of an outside conversation", () => {
  it("goes straight to the whole conversation when DevCorePilot has seen no turn yet", async () => {
    api.sessionConversation.mockImplementation((_id: string, f: boolean) =>
      Promise.resolve(f ? full : { ...measured, turns: [] }),
    );
    render(<TooltipProvider><ConversationDialog target={{ sessionId: "s2" }} title="Copy" onClose={vi.fn()} /></TooltipProvider>);
    expect(await screen.findByText("older question from before")).toBeInTheDocument();
    expect(screen.getByText("Estimated")).toBeInTheDocument();
  });
});

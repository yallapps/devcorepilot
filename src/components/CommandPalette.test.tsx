import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const { globalSearch } = vi.hoisted(() => ({
  globalSearch: vi.fn(() =>
    Promise.resolve([
      { kind: "session", id: "zz", title: "Old billing work", snippet: "added [backoff] to webhooks", sessionId: "zz", provider: "codex", updatedAt: null },
      { kind: "memory", id: "m1", title: "Webhook retries", snippet: "[backoff] with jitter", sessionId: null, provider: null, updatedAt: null },
    ]),
  ),
}));
vi.mock("../lib/api", () => ({ api: { globalSearch, settingSet: vi.fn() }, errorMessage: String }));

import { useApp } from "../stores/app";
import type { SessionGroup } from "../lib/types";
import { flattenGroups } from "./sessions/OrganizeDialogs";
import { CommandPalette } from "./CommandPalette";

describe("CommandPalette", () => {
  beforeEach(() => {
    useApp.setState({ sessions: {}, route: { name: "dashboard" } });
  });

  it("filters actions, runs them with Enter and keeps '>' for actions only", () => {
    const onClose = vi.fn();
    render(<CommandPalette open onClose={onClose} onBroadcast={() => {}} />);
    const input = screen.getByRole("textbox", { name: /command or search/i });
    fireEvent.change(input, { target: { value: ">memo" } });
    const options = screen.getAllByRole("option");
    expect(options).toHaveLength(1);
    expect(options[0]).toHaveTextContent("Memory");
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onClose).toHaveBeenCalled();
    expect(useApp.getState().route).toEqual({ name: "memory" });
    expect(globalSearch).not.toHaveBeenCalled();
  });

  it("shows full-text hits from conversations and memory with highlighted matches", async () => {
    render(<CommandPalette open onClose={() => {}} onBroadcast={() => {}} />);
    fireEvent.change(screen.getByRole("textbox", { name: /command or search/i }), { target: { value: "backoff" } });
    expect(await screen.findByText("Old billing work")).toBeInTheDocument();
    expect(screen.getByText("Found in conversations")).toBeInTheDocument();
    expect(screen.getByText("Found in memory")).toBeInTheDocument();
    expect(screen.getAllByText("backoff")[0].tagName).toBe("MARK");
  });
});

describe("flattenGroups", () => {
  it("lists sub-groups right under their parent with their depth", () => {
    const g = (id: string, parentId: string | null, sortOrder: number): SessionGroup => ({ id, name: id, parentId, color: null, sortOrder });
    const flat = flattenGroups([g("b", null, 2), g("a", null, 1), g("a1", "a", 3), g("a1x", "a1", 4)]);
    expect(flat.map((f) => `${f.group.id}:${f.depth}`)).toEqual(["a:0", "a1:1", "a1x:2", "b:0"]);
  });
});

import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const status = (installed: boolean) => ({ path: "C:/Users/u/.codex/hooks.json", installed, outdated: false, otherHooks: 1, unreadable: false });
const api = vi.hoisted(() => ({
  codexHooksStatus: vi.fn(),
  codexHooksInstall: vi.fn(),
  codexHooksUninstall: vi.fn(),
}));
vi.mock("../lib/api", () => ({ api, errorMessage: String, isTauri: true }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: vi.fn() }));

import { CodexHooksSetting } from "./CodexHooks";

describe("CodexHooksSetting", () => {
  it("installs only after confirmation and tells the user to trust the hooks in Codex", async () => {
    api.codexHooksStatus.mockResolvedValue(status(false));
    api.codexHooksInstall.mockResolvedValue(status(true));
    render(<CodexHooksSetting />);
    expect(await screen.findByText(/Not installed · 1 other hook in the file/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Install…" }));
    expect(api.codexHooksInstall).not.toHaveBeenCalled();
    expect(await screen.findByText(/DevCorePilot does not trust them for you/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(api.codexHooksInstall).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("/hooks", { selector: "code" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Install…" })).toBeDisabled();
  });
});

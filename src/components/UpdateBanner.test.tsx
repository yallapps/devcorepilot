import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../lib/api", () => ({ api: {}, errorMessage: String, isTauri: false }));

import { useUpdater } from "../lib/updater";
import { useApp } from "../stores/app";
import { TooltipProvider } from "./ui";
import { UpdateBanner } from "./UpdateBanner";

const session = (status: string) => ({ id: "s1", live: true, status }) as never;

describe("UpdateBanner", () => {
  const setSetting = vi.fn(() => Promise.resolve());
  beforeEach(() => {
    setSetting.mockClear();
    useUpdater.setState({ status: "idle", pending: null, dismissed: false, error: null });
  });

  it("asks once before checking github.com, and records the answer", () => {
    useApp.setState({ settings: {}, setSetting, sessions: {} });
    render(<TooltipProvider><UpdateBanner /></TooltipProvider>);
    expect(screen.getByText("Keep DevCorePilot up to date?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Not now" }));
    expect(setSetting).toHaveBeenCalledWith("updates.auto", false);
  });

  it("shows nothing when the user declined and no update is pending", () => {
    useApp.setState({ settings: { "updates.auto": false }, setSetting, sessions: {} });
    const { container } = render(<TooltipProvider><UpdateBanner /></TooltipProvider>);
    expect(container.textContent).toBe("");
  });

  it("never restarts while an agent is working", () => {
    const install = vi.fn(() => Promise.resolve());
    useUpdater.setState({ status: "ready", pending: { version: "0.2.1", install } });
    useApp.setState({ settings: { "updates.auto": true }, setSetting, sessions: { s1: session("working") }, info: { sessionBackend: "detached-host" } as never });
    const { rerender } = render(<TooltipProvider><UpdateBanner /></TooltipProvider>);
    expect(screen.getByText("DevCorePilot 0.2.1 is ready")).toBeTruthy();
    const restart = screen.getByRole("button", { name: /Restart to update/ }) as HTMLButtonElement;
    expect(restart.disabled).toBe(true);
    useApp.setState({ sessions: { s1: session("ready") } });
    rerender(<TooltipProvider><UpdateBanner /></TooltipProvider>);
    expect((screen.getByRole("button", { name: /Restart to update/ }) as HTMLButtonElement).disabled).toBe(false);
    expect(screen.getByText(/keep running during the update/)).toBeTruthy();
  });
});

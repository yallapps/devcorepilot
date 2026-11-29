import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

const { settingSet } = vi.hoisted(() => ({ settingSet: vi.fn(() => Promise.resolve()) }));
vi.mock("../../lib/api", () => ({
  api: { settingSet },
  errorMessage: (e: unknown) => String(e),
}));

import { useApp } from "../../stores/app";
import { TooltipProvider } from "../ui";
import { MuteButton } from "./SessionActions";

describe("MuteButton", () => {
  it("mutes and unmutes one session's notifications through its setting", async () => {
    useApp.setState({ settings: {} });
    render(
      <TooltipProvider>
        <MuteButton sessionId="s-1" />
      </TooltipProvider>,
    );
    const btn = screen.getByRole("button", { name: /Mute this session/i });
    expect(btn).toHaveAttribute("aria-pressed", "false");
    fireEvent.click(btn);
    expect(settingSet).toHaveBeenCalledWith("notifications.muted.s-1", true);
    expect(await screen.findByRole("button", { name: /Unmute this session/i })).toHaveAttribute("aria-pressed", "true");
  });
});

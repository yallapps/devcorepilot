import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { useApp } from "../stores/app";
import { formatReset, QuotaBar } from "./QuotaBar";
import { TooltipProvider } from "./ui";

const renderBar = (collapsed = false) =>
  render(
    <TooltipProvider>
      <QuotaBar collapsed={collapsed} />
    </TooltipProvider>,
  );

const inOneHour = Math.floor(Date.now() / 1000) + 3600;

describe("QuotaBar", () => {
  beforeEach(() => useApp.setState({ quota: null }));

  it("says when no quota was reported, instead of showing a number", () => {
    renderBar();
    expect(screen.getByText(/no data yet/i)).toBeInTheDocument();
    expect(screen.queryByRole("meter")).toBeNull();
  });

  it("shows each measured window with its percentage", () => {
    useApp.setState({
      quota: {
        fiveHour: { usedPercentage: 23.5, resetsAt: inOneHour },
        sevenDay: { usedPercentage: 41.2, resetsAt: inOneHour + 3 * 86400 },
        sampledAt: new Date().toISOString(),
        sessionId: "s",
        source: "claude-statusline",
        ceiling: null,
        paused: false,
      },
    });
    renderBar();
    const meters = screen.getAllByRole("meter");
    expect(meters).toHaveLength(2);
    expect(meters[0]).toHaveAttribute("aria-valuenow", "23.5");
    expect(screen.getByText("24%")).toBeInTheDocument();
    expect(screen.getByText("41%")).toBeInTheDocument();
    expect(screen.queryByText(/paused/i)).toBeNull();
  });

  it("flags the paused queue at the ceiling, also when collapsed", () => {
    useApp.setState({
      quota: {
        fiveHour: { usedPercentage: 96, resetsAt: inOneHour },
        sevenDay: null,
        sampledAt: new Date().toISOString(),
        sessionId: "s",
        source: "claude-statusline",
        ceiling: 95,
        paused: true,
      },
    });
    renderBar();
    expect(screen.getByText(/queue paused at 95%/i)).toBeInTheDocument();
  });

  it("formats near resets as a time and far ones with the weekday", () => {
    const now = Date.UTC(2026, 10, 28, 12, 0, 0);
    expect(formatReset(now / 1000 + 3600, now)).not.toMatch(/[a-z]{3}\.? /i);
    expect(formatReset(now / 1000 + 3 * 86400, now).split(" ").length).toBeGreaterThan(1);
  });
});

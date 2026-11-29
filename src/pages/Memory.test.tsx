import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MemoryConsentDialog } from "../components/memory/MemoryConsent";
import { TooltipProvider } from "../components/ui";
import type { AiMemoryItem } from "../lib/types";
import { itemsToText, textToItems } from "./Memory";

describe("memory items editing", () => {
  it("round-trips items through the editable text form", () => {
    const items: AiMemoryItem[] = [
      { kind: "decision", text: "Use argon2", done: false },
      { kind: "task", text: "Write tests", done: true },
    ];
    expect(itemsToText(items)).toBe("decision: Use argon2\n[x] task: Write tests");
    expect(textToItems(itemsToText(items))).toEqual(items);
  });

  it("keeps free lines as discoveries and ignores blank lines", () => {
    expect(textToItems("  \nThe build needs Node 20\nPreference: short commits\n")).toEqual([
      { kind: "discovery", text: "The build needs Node 20", done: false },
      { kind: "preference", text: "short commits", done: false },
    ]);
  });
});

describe("consent dialog", () => {
  it("states that the conversation goes to the provider and stays local otherwise", () => {
    render(
      <TooltipProvider>
        <MemoryConsentDialog open onOpenChange={() => {}} onEnabled={() => {}} />
      </TooltipProvider>,
    );
    expect(screen.getByText(/The conversation is sent to the provider/i)).toBeInTheDocument();
    expect(screen.getByText(/only on this computer/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /I agree, turn it on/i })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Not now/i })).toBeInTheDocument();
  });
});

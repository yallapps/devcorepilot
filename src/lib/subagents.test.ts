import { describe, expect, it } from "vitest";
import { setSubagents, subagentSummary, useSubagents } from "./subagents";

describe("subagents", () => {
  it("are summarized by type and removed when none is left", () => {
    expect(subagentSummary(["Explore", "Explore", "Plan"])).toBe("Explore ×2, Plan");
    setSubagents("s1", ["Explore"]);
    expect(useSubagents.getState().agents.s1).toEqual(["Explore"]);
    setSubagents("s1", []);
    expect(useSubagents.getState().agents.s1).toBeUndefined();
  });
});

import { describe, expect, it } from "vitest";
import { contextLimit } from "./contextUse";

describe("context warning level", () => {
  it("defaults to 80 %, 0 turns it off", () => {
    expect(contextLimit({})).toBe(80);
    expect(contextLimit({ "usage.contextWarnPercent": 90 })).toBe(90);
    expect(contextLimit({ "usage.contextWarnPercent": 0 })).toBeNull();
  });
});

import { describe, expect, it } from "vitest";
import { DEFAULT_TERMINAL_FONT, terminalFontStack } from "./fonts";

describe("terminal font", () => {
  it("uses the chosen font first, with monospace fallbacks", () => {
    expect(terminalFontStack("Consolas")).toMatch(/^"Consolas", .*monospace$/);
  });

  it("ignores names outside the list (the value comes from a setting)", () => {
    for (const bad of [undefined, 42, "", "Comic Sans MS", 'x"; color: red']) {
      expect(terminalFontStack(bad)).toBe(terminalFontStack(DEFAULT_TERMINAL_FONT));
    }
  });
});

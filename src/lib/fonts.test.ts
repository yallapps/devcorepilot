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

describe("terminal font migration (redesign)", () => {
  it("moves a saved 0.4.0 default to the built-in font once, keeps any other choice", async () => {
    const { terminalFontMigration, BUNDLED_FONT, FONT_MIGRATED_SETTING } = await import("./fonts");
    expect(terminalFontMigration({ "terminal.fontFamily": "Cascadia Mono" })).toEqual({ [FONT_MIGRATED_SETTING]: true, "terminal.fontFamily": BUNDLED_FONT });
    expect(terminalFontMigration({ "terminal.fontFamily": "Consolas" })).toEqual({ [FONT_MIGRATED_SETTING]: true });
    expect(terminalFontMigration({})).toEqual({ [FONT_MIGRATED_SETTING]: true });
    expect(terminalFontMigration({ "terminal.fontFamily": "Cascadia Mono", [FONT_MIGRATED_SETTING]: true })).toEqual({});
  });
});

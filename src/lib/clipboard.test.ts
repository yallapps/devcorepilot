import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ readText: vi.fn(), writeText: vi.fn() }));

import { terminalClipboardAction } from "./clipboard";

const k = (key: string, mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  ...mods,
});

describe("terminalClipboardAction", () => {
  it("pastes with Ctrl+V, Ctrl+Shift+V, Cmd+V and Shift+Insert", () => {
    expect(terminalClipboardAction(k("v", { ctrlKey: true }), false)).toBe("paste");
    expect(terminalClipboardAction(k("V", { ctrlKey: true, shiftKey: true }), false)).toBe("paste");
    expect(terminalClipboardAction(k("v", { metaKey: true }), false)).toBe("paste");
    expect(terminalClipboardAction(k("Insert", { shiftKey: true }), false)).toBe("paste");
  });

  it("Ctrl+C copies only with a selection, otherwise it stays an interrupt", () => {
    expect(terminalClipboardAction(k("c", { ctrlKey: true }), true)).toBe("copy");
    expect(terminalClipboardAction(k("c", { ctrlKey: true }), false)).toBe("none");
  });

  it("Ctrl+Shift+C, Cmd+C and Ctrl+Insert copy", () => {
    expect(terminalClipboardAction(k("C", { ctrlKey: true, shiftKey: true }), true)).toBe("copy");
    expect(terminalClipboardAction(k("c", { metaKey: true }), true)).toBe("copy");
    expect(terminalClipboardAction(k("Insert", { ctrlKey: true }), true)).toBe("copy");
  });

  it("leaves other keys to the terminal", () => {
    expect(terminalClipboardAction(k("v"), false)).toBe("none");
    expect(terminalClipboardAction(k("x", { ctrlKey: true }), false)).toBe("none");
    expect(terminalClipboardAction(k("v", { ctrlKey: true, altKey: true }), false)).toBe("none");
  });
});

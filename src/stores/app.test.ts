import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../lib/api", () => ({
  api: { settingSet: vi.fn(() => Promise.resolve()) },
  errorMessage: (e: unknown) => String(e),
}));

import { useApp } from "./app";

describe("workspace layout", () => {
  beforeEach(() => {
    useApp.setState({ layout: "1", panes: [null], activePane: 0, route: { name: "dashboard" } });
  });

  it("opens a session in the active pane and navigates to the workspace", () => {
    useApp.getState().openInWorkspace("a");
    expect(useApp.getState().panes).toEqual(["a"]);
    expect(useApp.getState().route).toEqual({ name: "workspace" });
  });

  it("fills free panes before replacing the active one", () => {
    const st = useApp.getState();
    st.setLayout("4");
    st.openInWorkspace("a");
    useApp.getState().openInWorkspace("b");
    expect(useApp.getState().panes).toEqual(["a", "b", null, null]);
  });

  it("keeps sessions visible when switching to a smaller layout", () => {
    useApp.setState({ layout: "4", panes: [null, null, "c", null], activePane: 2 });
    useApp.getState().setLayout("2");
    expect(useApp.getState().panes).toEqual(["c", null]);
    expect(useApp.getState().activePane).toBe(1);
  });

  it("never shows the same session twice", () => {
    useApp.setState({ layout: "2", panes: ["a", null], activePane: 1 });
    useApp.getState().openInWorkspace("a", 1);
    expect(useApp.getState().panes).toEqual([null, "a"]);
  });
});

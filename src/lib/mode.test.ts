import { describe, expect, it } from "vitest";
import { inMode, modeOf, runningInOrder } from "./mode";
import type { Project, Session } from "./types";

const s = (id: string, provider: Session["provider"], projectId: string | null, live = true): Session =>
  ({
    id, provider, projectId, live, name: id, cwd: "/", status: "ready", statusConfidence: "measured", pid: 1, exitCode: null,
    lastMessage: null, worktreePath: null, archived: false, createdAt: "2026-12-12T10:00:00Z", startedAt: null, endedAt: null,
    lastActivityAt: `2026-12-12T10:0${id.length}:00Z`, groupId: null, pinned: false, color: null, providerSessionId: null,
  }) as Session;

describe("display mode", () => {
  it("reads the setting, all agents by default", () => {
    expect(modeOf({})).toBe("all");
    expect(modeOf({ "ui.mode": "claude" })).toBe("claude");
    expect(modeOf({ "ui.mode": "weird" })).toBe("all");
  });

  it("keeps Claude Code only in Claude mode", () => {
    expect(inMode({ provider: "codex" }, "claude")).toBe(false);
    expect(inMode({ provider: "claude-code" }, "claude")).toBe(true);
    expect(inMode({ provider: "shell" }, "all")).toBe(true);
  });

  it("lists running sessions grouped by project, filtered by mode", () => {
    const projects = [{ id: "p1" }, { id: "p2" }] as Project[];
    const sessions = Object.fromEntries(
      [s("a", "claude-code", "p2"), s("bb", "codex", "p1"), s("ccc", "claude-code", "p1"), s("dddd", "claude-code", "p1", false), s("e", "shell", null)].map((x) => [x.id, x]),
    );
    expect(runningInOrder(sessions, projects, "all").map((x) => x.projectId)).toEqual(["p1", "p1", "p2", null]);
    expect(runningInOrder(sessions, projects, "claude").map((x) => x.id).sort()).toEqual(["a", "ccc"]);
    expect(runningInOrder(sessions, projects, "claude")[0]!.projectId).toBe("p1");
  });
});

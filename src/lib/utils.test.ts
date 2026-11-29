import { describe, expect, it } from "vitest";
import type { Session } from "./types";
import { basename, fillTemplate, formatDuration, relativeTime, samePath, sessionLifecycle, templateVariables } from "./utils";

const base: Session = {
  id: "00000000-0000-4000-8000-000000000000",
  projectId: null,
  provider: "claude-code",
  name: "s",
  cwd: "/p",
  providerSessionId: null,
  status: "stopped",
  statusConfidence: "measured",
  pid: null,
  exitCode: 0,
  lastMessage: null,
  worktreePath: null,
  archived: false,
  createdAt: "2026-11-28T10:00:00.000Z",
  startedAt: null,
  endedAt: "2026-11-28T10:05:00.000Z",
  lastActivityAt: null,
  groupId: null,
  pinned: false,
  color: null,
  live: false,
};

describe("sessionLifecycle", () => {
  it("distinguishes live, orphaned, resumable and historical sessions", () => {
    expect(sessionLifecycle({ ...base, live: true })).toBe("live");
    expect(sessionLifecycle({ ...base, pid: 42, endedAt: null })).toBe("orphaned");
    expect(sessionLifecycle({ ...base, providerSessionId: "abc" })).toBe("resumable");
    expect(sessionLifecycle(base)).toBe("historical");
  });
});

describe("templates", () => {
  it("fills known variables and keeps unknown ones", () => {
    expect(fillTemplate("Review {{ file }} in {{project}} {{x}}", { file: "a.ts", project: "P" })).toBe("Review a.ts in P {{x}}");
    expect(templateVariables("{{a}} {{ b }} {{a}}")).toEqual(["a", "b"]);
  });
});

describe("formatting", () => {
  it("formats durations", () => {
    expect(formatDuration(42)).toBe("42s");
    expect(formatDuration(125)).toBe("2m 5s");
    expect(formatDuration(3720)).toBe("1h 2m");
  });
  it("formats relative times", () => {
    const now = Date.parse("2026-11-28T12:00:00Z");
    expect(relativeTime("2026-11-28T11:59:58Z", now)).toBe("just now");
    expect(relativeTime("2026-11-28T11:30:00Z", now)).toBe("30m ago");
    expect(relativeTime(null, now)).toBe("—");
  });
  it("compares paths across separators and case", () => {
    expect(samePath("C:\\Dev\\Proj\\", "c:/dev/proj")).toBe(true);
    expect(basename("C:\\Dev\\Proj")).toBe("Proj");
    expect(basename("/home/u/proj/")).toBe("proj");
  });
});

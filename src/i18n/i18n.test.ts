import { describe, expect, it } from "vitest";
import common from "./locales/common";
import layout from "./locales/layout";
import pages from "./locales/pages";
import sessions from "./locales/sessions";
import settings from "./locales/settings";
import updates from "./locales/updates";
import { resolveLang, translate } from "./index";

describe("i18n", () => {
  it("every English message has a French translation (and nothing extra)", () => {
    for (const area of [common, layout, pages, sessions, settings, updates]) {
      expect(Object.keys(area.fr).sort()).toEqual(Object.keys(area.en).sort());
      for (const [k, v] of Object.entries(area.fr)) {
        expect(typeof v === "function" || (typeof v === "string" && v.trim().length > 0), k).toBe(true);
      }
    }
  });

  it("keeps placeholders in both languages", () => {
    const names = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join(",");
    for (const area of [common, layout, pages, sessions, settings, updates]) {
      for (const [k, en] of Object.entries(area.en)) {
        const fr = (area.fr as Record<string, unknown>)[k];
        if (typeof en === "string" && typeof fr === "string") expect(names(fr), k).toBe(names(en));
      }
    }
  });

  it("resolves the setting and translates with variables and plurals", () => {
    expect(resolveLang("fr")).toBe("fr");
    expect(resolveLang("en")).toBe("en");
    expect(["en", "fr"]).toContain(resolveLang("system"));
    expect(translate("fr", "status.ready")).toBe("Prêt");
    expect(translate("en", "time.minutesAgo", { n: 3 })).toBe("3m ago");
    expect(translate("fr", "time.minutesAgo", { n: 3 })).toBe("il y a 3 min");
    expect(translate("en", "common.sessions", { n: 1 })).toBe("1 session");
    expect(translate("en", "common.sessions", { n: 0 })).toBe("0 sessions");
    expect(translate("fr", "common.sessions", { n: 0 })).toBe("0 session");
    expect(translate("fr", "common.sessions", { n: 2 })).toBe("2 sessions");
  });
});

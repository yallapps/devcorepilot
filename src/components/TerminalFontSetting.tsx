import { useMemo } from "react";
import { useT } from "../i18n";
import { BUNDLED_FONT, DEFAULT_TERMINAL_FONT, installedMonoFonts, TERMINAL_FONT_SETTING, terminalFontStack } from "../lib/fonts";
import { useApp } from "../stores/app";
import { Select } from "./ui";

/** Settings › Terminal: font of the session terminals, with a live sample. */
export function TerminalFontSetting() {
  const t = useT();
  const settings = useApp((s) => s.settings);
  const setSetting = useApp((s) => s.setSetting);
  const installed = useMemo(installedMonoFonts, []);
  const current = typeof settings[TERMINAL_FONT_SETTING] === "string" ? (settings[TERMINAL_FONT_SETTING] as string) : DEFAULT_TERMINAL_FONT;
  const size = Number(settings["terminal.fontSize"] ?? 13);
  const options = installed.includes(current) ? installed : [current, ...installed];
  return (
    <div className="rounded-md px-1 py-2">
      <div className="flex items-center justify-between gap-6">
        <div>
          <div className="text-[13px]">{t("settings.terminal.font")}</div>
          <div className="text-[11px] text-fg-subtle">{t("settings.terminal.fontHint")}</div>
        </div>
        <Select
          className="w-48 shrink-0"
          aria-label={t("settings.terminal.font")}
          value={current}
          onChange={(e) => void setSetting(TERMINAL_FONT_SETTING, e.target.value)}
        >
          {options.map((f) => (
            <option key={f} value={f}>
              {f === BUNDLED_FONT ? t("settings.terminal.fontBundled") : installed.includes(f) ? f : t("settings.terminal.fontMissing", { name: f })}
            </option>
          ))}
        </Select>
      </div>
      <div
        className="mt-2 overflow-hidden rounded-md border border-border px-3 py-2 text-fg"
        style={{ fontFamily: terminalFontStack(current), fontSize: size, lineHeight: 1.2, background: "var(--term-bg)" }}
        aria-hidden
      >
        <div>
          <span style={{ color: "var(--success)" }}>~/project</span> <span style={{ color: "var(--accent)" }}>❯</span> claude --resume
        </div>
        <div className="text-fg-muted">{"0O 1lI {}[]() => != === ->"}</div>
      </div>
    </div>
  );
}

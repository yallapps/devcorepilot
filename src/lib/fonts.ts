// Terminal font (setting `terminal.fontFamily`): chosen among common monospace fonts that are
// installed on this computer. Unknown or missing names fall back to the system's monospace font.

export const TERMINAL_FONT_SETTING = "terminal.fontFamily";
/** Shipped with the app (@fontsource-variable/jetbrains-mono, OFL): available on every computer. */
export const BUNDLED_FONT = "JetBrains Mono Variable";
export const DEFAULT_TERMINAL_FONT = BUNDLED_FONT;

/** Candidates offered in Settings (only those found on this computer are listed). */
export const MONO_FONTS = [
  BUNDLED_FONT,
  "Cascadia Mono",
  "Cascadia Code",
  "Consolas",
  "JetBrains Mono",
  "Fira Code",
  "Source Code Pro",
  "Hack",
  "IBM Plex Mono",
  "Ubuntu Mono",
  "DejaVu Sans Mono",
  "Liberation Mono",
  "Noto Sans Mono",
  "SF Mono",
  "Menlo",
  "Monaco",
  "Courier New",
];

/** Default of 0.4.0, kept by anyone who opened the setting then; replaced once by the built-in font. */
export const PREVIOUS_DEFAULT_FONT = "Cascadia Mono";
export const FONT_MIGRATED_SETTING = "terminal.fontMigrated";

/**
 * One-time move to the redesign's terminal font: a saved 0.4.0 default becomes the built-in font;
 * any other choice is kept. Returns the settings to write (empty when nothing changes).
 */
export function terminalFontMigration(settings: Record<string, unknown>): Record<string, unknown> {
  if (settings[FONT_MIGRATED_SETTING]) return {};
  const out: Record<string, unknown> = { [FONT_MIGRATED_SETTING]: true };
  if (settings[TERMINAL_FONT_SETTING] === PREVIOUS_DEFAULT_FONT) out[TERMINAL_FONT_SETTING] = BUNDLED_FONT;
  return out;
}

const FALLBACK = `Consolas, "DejaVu Sans Mono", Menlo, monospace`;

/** CSS font stack for the terminal. Only names from the list are used (the value comes from a setting). */
export function terminalFontStack(name: unknown): string {
  const chosen = typeof name === "string" && MONO_FONTS.includes(name) ? name : DEFAULT_TERMINAL_FONT;
  return `"${chosen}", ${FALLBACK}`;
}

let ctx: CanvasRenderingContext2D | null | undefined;

/** Whether a font is installed: text measured with it differs from both generic fallbacks. */
export function fontInstalled(name: string): boolean {
  if (ctx === undefined) {
    try {
      ctx = document.createElement("canvas").getContext("2d");
    } catch {
      ctx = null;
    }
  }
  if (!ctx) return false;
  const sample = "mmmmmmmmmmlli10OO@#";
  const width = (font: string) => {
    ctx!.font = `32px ${font}`;
    return ctx!.measureText(sample).width;
  };
  return ["monospace", "serif"].some((generic) => width(`"${name}", ${generic}`) !== width(generic));
}

export function installedMonoFonts(): string[] {
  return MONO_FONTS.filter((f) => f === BUNDLED_FONT || fontInstalled(f));
}

import { useEffect } from "react";
import { api, isTauri } from "../lib/api";
import { useLang } from "./index";

/** Setting read by the native side (notifications, tray menu) — see src-tauri/src/i18n.rs. */
export const RESOLVED_LANGUAGE_SETTING = "appearance.languageResolved";

/**
 * Keeps the document language and the native side in the interface language ("system"
 * resolved here, where the system language is known).
 */
export function LanguageSync() {
  const lang = useLang();
  useEffect(() => {
    document.documentElement.lang = lang;
    if (isTauri) void api.settingSet(RESOLVED_LANGUAGE_SETTING, lang).catch(() => {});
  }, [lang]);
  return null;
}

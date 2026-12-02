// Interface languages (B.9): English (source) and French.
//
// Messages live in `locales/*.ts`, one file per area, each built with `defineLocale(en, fr)`:
// TypeScript refuses a French dictionary that misses a key, so no text can stay untranslated.
// A message is a string with `{name}` placeholders, or a function for plurals.
//
//   const t = useT();          // in components: re-renders when the language changes
//   t("sidebar.dashboard")
//   t("time.minutesAgo", { n: 3 })
//   tr("status.ready")         // outside React (stores, helpers): current language
import { useCallback } from "react";
import { useApp } from "../stores/app";
import common from "./locales/common";
import layout from "./locales/layout";
import pages from "./locales/pages";
import sessions from "./locales/sessions";
import settings from "./locales/settings";
import updates from "./locales/updates";
import overlaps from "./locales/overlaps";

export type Lang = "en" | "fr";
export type LangSetting = Lang | "system";
import type { Dict, Vars } from "./define";
export type { Vars } from "./define";

const all = [common, layout, pages, sessions, settings, updates, overlaps] as const;
type Keys<T> = T extends { en: infer E } ? keyof E : never;
export type MessageKey = Keys<(typeof all)[number]> & string;

const dictionaries: Record<Lang, Dict> = { en: {}, fr: {} };
for (const area of all) {
  for (const k of Object.keys(area.en)) {
    if (k in dictionaries.en) throw new Error(`duplicate message key: ${k}`);
  }
  Object.assign(dictionaries.en, area.en);
  Object.assign(dictionaries.fr, area.fr);
}

/** Setting key (stored in SQLite like the theme). */
export const LANGUAGE_SETTING = "appearance.language";

export function systemLang(): Lang {
  const l = (typeof navigator !== "undefined" && (navigator.languages?.[0] ?? navigator.language)) || "en";
  return l.toLowerCase().startsWith("fr") ? "fr" : "en";
}

export function resolveLang(setting: unknown): Lang {
  return setting === "fr" || setting === "en" ? setting : systemLang();
}

export function translate(lang: Lang, key: MessageKey, vars: Vars = {}): string {
  const msg = dictionaries[lang][key] ?? dictionaries.en[key];
  if (msg == null) return key;
  if (typeof msg === "function") return msg(vars);
  return msg.replace(/\{(\w+)\}/g, (m, name: string) => (name in vars ? String(vars[name]) : m));
}

/** Current interface language. */
export function currentLang(): Lang {
  return resolveLang(useApp.getState().settings[LANGUAGE_SETTING]);
}

/** Translation outside React components. */
export function tr(key: MessageKey, vars?: Vars): string {
  return translate(currentLang(), key, vars);
}

export type T = (key: MessageKey, vars?: Vars) => string;

/** Translation in components; re-renders them when the language changes. */
export function useT(): T {
  const lang = useApp((s) => resolveLang(s.settings[LANGUAGE_SETTING]));
  // Stable for a given language: safe in effect / memo dependencies.
  return useCallback<T>((key, vars) => translate(lang, key, vars), [lang]);
}

export function useLang(): Lang {
  return useApp((s) => resolveLang(s.settings[LANGUAGE_SETTING]));
}


/** Locale for dates and numbers: French formats in French, the system's formats in English. */
export function dateLocale(): string | undefined {
  return currentLang() === "fr" ? "fr-FR" : undefined;
}

// Building blocks of the locale files (kept apart from index.ts to avoid an import cycle).
export type Vars = Record<string, string | number>;
export type Msg = string | ((v: Vars) => string);
export type Dict = Record<string, Msg>;

/** Builds one area's dictionaries; `fr` must have exactly the keys of `en`. */
export function defineLocale<E extends Dict>(en: E, fr: { [K in keyof E]: Msg }) {
  return { en, fr };
}

/** Plural helpers for message functions. English: 1 is singular. French: 0 and 1 are singular. */
export const pluralEn = (n: number | string, one: string, many: string) => (Number(n) === 1 ? one : many);
export const pluralFr = (n: number | string, one: string, many: string) => (Math.abs(Number(n)) < 2 ? one : many);

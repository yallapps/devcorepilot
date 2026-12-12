import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronRight, FolderPlus, X } from "lucide-react";
import { useState } from "react";
import { useT } from "../../i18n";
import type { LaunchOptions } from "../../lib/types";
import { Input, Label, Select } from "../ui";

/** Documented `claude --help` values. Modes where Claude does not ask the user are not offered. */
export const EFFORTS = ["low", "medium", "high", "xhigh", "max"] as const;
export const PERMISSION_MODES = ["manual", "acceptEdits", "plan"] as const;
const MODEL_ALIASES = ["opus", "sonnet", "fable", "haiku"];

export const emptyLaunch = (): LaunchOptions => ({ model: null, effort: null, permissionMode: null, addDirs: [] });

export function hasLaunchOptions(o: LaunchOptions | null | undefined): o is LaunchOptions {
  return Boolean(o && (o.model || o.effort || o.permissionMode || o.addDirs.length > 0));
}

/** One line for lists and details: "opus · effort high · plan · +2 folders". */
export function useLaunchSummary() {
  const t = useT();
  return (o: LaunchOptions | null | undefined): string | null => {
    if (!hasLaunchOptions(o)) return null;
    const parts = [
      o.model,
      o.effort && t("sessions.launch.effortShort", { level: o.effort }),
      o.permissionMode && t(`sessions.launch.mode.${o.permissionMode}` as "sessions.launch.mode.plan"),
      o.addDirs.length > 0 && t("sessions.launch.dirsShort", { n: o.addDirs.length }),
    ];
    return parts.filter(Boolean).join(" · ");
  };
}

/**
 * Claude Code options for one session: model, effort, permission mode, extra folders. Folded by
 * default; empty means Claude's own settings.
 */
export function ClaudeLaunchOptions({ value, onChange }: { value: LaunchOptions; onChange: (o: LaunchOptions) => void }) {
  const t = useT();
  const summary = useLaunchSummary()(value);
  const [open, setOpen] = useState(hasLaunchOptions(value));
  const set = (patch: Partial<LaunchOptions>) => onChange({ ...value, ...patch });
  const addDir = async () => {
    const dir = await openDialog({ directory: true, multiple: false, title: t("sessions.launch.addDirTitle") });
    if (typeof dir === "string" && !value.addDirs.includes(dir)) set({ addDirs: [...value.addDirs, dir] });
  };
  return (
    <div className="rounded-md border border-border bg-panel">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-full items-center gap-1.5 px-2.5 py-2 text-left text-xs font-medium text-fg-muted hover:text-fg"
      >
        {open ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
        <span>{t("sessions.launch.title")}</span>
        <span className="ml-auto truncate font-normal text-fg-subtle">{summary ?? t("sessions.launch.claudeDefaults")}</span>
      </button>
      {open && (
        <div className="grid grid-cols-2 gap-3 border-t border-border p-2.5">
          <div>
            <Label>{t("sessions.launch.model")}</Label>
            <Input
              value={value.model ?? ""}
              list="dcp-claude-models"
              maxLength={80}
              placeholder={t("sessions.launch.defaultShort")}
              aria-label={t("sessions.launch.model")}
              onChange={(e) => set({ model: e.target.value || null })}
            />
            <datalist id="dcp-claude-models">
              {MODEL_ALIASES.map((m) => <option key={m} value={m} />)}
            </datalist>
          </div>
          <div>
            <Label>{t("sessions.launch.effort")}</Label>
            <Select value={value.effort ?? ""} aria-label={t("sessions.launch.effort")} onChange={(e) => set({ effort: e.target.value || null })}>
              <option value="">{t("sessions.launch.defaultShort")}</option>
              {EFFORTS.map((e) => <option key={e} value={e}>{e}</option>)}
            </Select>
          </div>
          <div className="col-span-2">
            <Label>{t("sessions.launch.permissions")}</Label>
            <Select value={value.permissionMode ?? ""} aria-label={t("sessions.launch.permissions")} onChange={(e) => set({ permissionMode: e.target.value || null })}>
              <option value="">{t("sessions.launch.default")}</option>
              {PERMISSION_MODES.map((m) => (
                <option key={m} value={m}>{t(`sessions.launch.mode.${m}` as "sessions.launch.mode.plan")} — {t(`sessions.launch.modeHint.${m}` as "sessions.launch.modeHint.plan")}</option>
              ))}
            </Select>
            <p className="mt-1 text-[11px] text-fg-subtle">{t("sessions.launch.noAutoApprove")}</p>
          </div>
          <div className="col-span-2">
            <Label hint={<button type="button" className="inline-flex items-center gap-1 text-accent hover:underline" onClick={() => void addDir()}><FolderPlus className="size-3" /> {t("sessions.launch.addDir")}</button>}>
              {t("sessions.launch.dirs")}
            </Label>
            {value.addDirs.length === 0 ? (
              <p className="text-[11px] text-fg-subtle">{t("sessions.launch.noDirs")}</p>
            ) : (
              <ul className="space-y-1">
                {value.addDirs.map((d) => (
                  <li key={d} className="flex items-center gap-2 rounded bg-bg px-2 py-1 font-mono text-[11px]">
                    <span className="min-w-0 flex-1 truncate" title={d}>{d}</span>
                    <button type="button" aria-label={t("sessions.launch.removeDir", { dir: d })} className="text-fg-subtle hover:text-danger" onClick={() => set({ addDirs: value.addDirs.filter((x) => x !== d) })}>
                      <X className="size-3" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

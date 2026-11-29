import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { api, errorMessage, isTauri } from "../lib/api";
import type { CodexHooksStatus } from "../lib/types";
import { useT } from "../i18n";
import { useApp } from "../stores/app";
import { Button, ConfirmDialog } from "./ui";

/** Current state of DevCorePilot's Codex hooks (null while unknown). */
export function useCodexHooks(enabled = true) {
  const [status, setStatus] = useState<CodexHooksStatus | null>(null);
  useEffect(() => {
    if (!enabled || !isTauri) return;
    api.codexHooksStatus().then(setStatus, () => setStatus(null));
  }, [enabled]);
  return [status, setStatus] as const;
}

/**
 * Opt-in Codex hooks (TD-025). Writing them is an explicit action; running them requires the
 * user to trust them in Codex itself (`/hooks`). DevCorePilot never trusts them for the user.
 */
export function CodexHooksSetting() {
  const t = useT();
  const { toast } = useApp();
  const [status, setStatus] = useCodexHooks();
  const [confirm, setConfirm] = useState<"install" | "uninstall" | null>(null);

  const state = !status
    ? t("settings.codexHooks.unknown")
    : status.unreadable
      ? t("settings.codexHooks.unreadable")
      : status.installed
        ? t("settings.codexHooks.installed")
        : status.outdated
          ? t("settings.codexHooks.outdated")
          : t("settings.codexHooks.notInstalled");

  return (
    <div className="rounded-md border border-border p-3 text-xs">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] text-fg">{t("settings.codexHooks.title")}</div>
          <div className="mt-0.5 text-fg-subtle">
            {t("settings.codexHooks.description")}
          </div>
          <div className="mt-1 text-fg-muted" role="status">
            {state}
            {status && status.otherHooks > 0 && t("settings.codexHooks.others", { n: status.otherHooks })}
          </div>
        </div>
        <div className="flex shrink-0 gap-2">
          {status && (status.installed || status.outdated) && (
            <Button size="sm" variant="ghost" onClick={() => setConfirm("uninstall")}>{t("settings.codexHooks.remove")}</Button>
          )}
          <Button size="sm" variant="secondary" disabled={!status || status.unreadable || status.installed} onClick={() => setConfirm("install")}>
            {status?.outdated ? t("settings.codexHooks.reinstall") : t("settings.codexHooks.install")}
          </Button>
        </div>
      </div>
      {status && (status.installed || status.outdated) && (
        <div className="mt-2 rounded border border-border bg-bg-subtle p-2 text-fg-muted">
          {t("settings.codexHooks.trustBefore")} <b className="text-fg">{t("settings.codexHooks.trustYou")}</b> {t("settings.codexHooks.trustMid")} <code>/hooks</code>{t("settings.codexHooks.trustAfter")}{" "}
          <button className="text-accent hover:underline" onClick={() => void revealItemInDir(status.path)}>{t("settings.codexHooks.showFile")}</button>
        </div>
      )}
      <ConfirmDialog
        open={confirm === "install"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("settings.codexHooks.installTitle")}
        confirmLabel={t("settings.codexHooks.installLabel")}
        body={
          <div className="space-y-2">
            <p>
              {t("settings.codexHooks.installBody1Before")} <code className="break-all">{status?.path}</code>{t("settings.codexHooks.installBody1After")}
            </p>
            <p>
              {t("settings.codexHooks.installBody2")}
            </p>
            <p>{t("settings.codexHooks.installBody3Before")} <code>/hooks</code>{t("settings.codexHooks.installBody3After")}</p>
          </div>
        }
        onConfirm={async () => {
          try {
            setStatus(await api.codexHooksInstall());
            toast({ kind: "success", title: t("settings.codexHooks.installedToast"), body: t("settings.codexHooks.installedToastBody") });
          } catch (e) {
            toast({ kind: "error", title: t("settings.codexHooks.installFailed"), body: errorMessage(e) });
          }
        }}
      />
      <ConfirmDialog
        open={confirm === "uninstall"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={t("settings.codexHooks.removeTitle")}
        confirmLabel={t("settings.codexHooks.remove")}
        body={t("settings.codexHooks.removeBody")}
        onConfirm={async () => {
          try {
            setStatus(await api.codexHooksUninstall());
          } catch (e) {
            toast({ kind: "error", title: t("settings.codexHooks.removeFailed"), body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}

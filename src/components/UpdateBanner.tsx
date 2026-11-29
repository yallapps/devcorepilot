import { Download, RefreshCw, X } from "lucide-react";
import { useEffect } from "react";
import { useT } from "../i18n";
import { AUTO_SETTING, checkForUpdate, installAndRestart, scheduleChecks, useUpdater } from "../lib/updater";
import { relativeTime } from "../lib/utils";
import { useApp } from "../stores/app";
import { Button, Switch } from "./ui";

/** Whether an agent is working right now (an update never restarts the app under it). */
function useAgentsWorking(): boolean {
  return useApp((s) => Object.values(s.sessions).some((x) => x.live && x.status === "working"));
}

/**
 * Bottom-left card: asks once whether to check for updates automatically, then announces a
 * downloaded update with "Restart to update". Mounted once settings are loaded.
 */
export function UpdateBanner() {
  const t = useT();
  const auto = useApp((s) => s.settings[AUTO_SETTING]);
  const setSetting = useApp((s) => s.setSetting);
  const persistent = useApp((s) => s.info?.sessionBackend === "detached-host");
  const { status, pending, dismissed, error } = useUpdater();
  const working = useAgentsWorking();

  useEffect(() => scheduleChecks(auto === true), [auto]);

  if (auto === undefined) {
    return (
      <Card>
        <div className="text-[13px] font-medium">{t("updates.askTitle")}</div>
        <p className="mt-1 text-xs text-fg-muted">{t("updates.askBody")}</p>
        <div className="mt-3 flex justify-end gap-2">
          <Button size="sm" variant="ghost" onClick={() => void setSetting(AUTO_SETTING, false)}>
            {t("updates.askNo")}
          </Button>
          <Button size="sm" variant="primary" onClick={() => void setSetting(AUTO_SETTING, true)}>
            {t("updates.askYes")}
          </Button>
        </div>
      </Card>
    );
  }

  if (!pending || dismissed) return null;
  const installing = status === "installing";
  return (
    <Card>
      <button
        className="absolute right-2 top-2 rounded p-1 text-fg-subtle hover:bg-hover hover:text-fg"
        aria-label={t("updates.later")}
        onClick={() => useUpdater.setState({ dismissed: true })}
      >
        <X className="size-3.5" />
      </button>
      <div className="flex items-center gap-2 text-[13px] font-medium">
        <Download className="size-4 text-accent" /> {t("updates.readyTitle", { version: pending.version })}
      </div>
      <p className="mt-1 text-xs text-fg-muted">
        {working ? t("updates.waitWorking") : persistent ? t("updates.sessionsKept") : t("updates.sessionsStop")}
      </p>
      {error && <p className="mt-1 text-xs text-danger">{error}</p>}
      <div className="mt-3 flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={() => useUpdater.setState({ dismissed: true })}>
          {t("updates.later")}
        </Button>
        <Button size="sm" variant="primary" disabled={working || installing} loading={installing} onClick={() => void installAndRestart()}>
          <RefreshCw /> {t("updates.restart")}
        </Button>
      </div>
    </Card>
  );
}

function Card({ children }: { children: React.ReactNode }) {
  return (
    <div className="pointer-events-auto fixed bottom-4 left-4 z-[55] w-80 rounded-lg border border-border-strong bg-panel p-3 pr-8 shadow-2xl" role="status">
      {children}
    </div>
  );
}

/** Settings › Updates. */
export function UpdatesSetting() {
  const t = useT();
  const auto = useApp((s) => s.settings[AUTO_SETTING] === true);
  const setSetting = useApp((s) => s.setSetting);
  const version = useApp((s) => s.info?.version);
  const { status, error, lastChecked, pending, progress } = useUpdater();
  const line =
    status === "checking"
      ? t("updates.checking")
      : status === "downloading"
        ? t("updates.downloading", { pct: progress == null ? "…" : `${Math.round(progress * 100)} %` })
        : pending
          ? t("updates.readyTitle", { version: pending.version })
          : status === "up-to-date"
            ? t("updates.upToDate")
            : status === "error"
              ? t("updates.checkFailed", { error: error ?? "" })
              : lastChecked
                ? t("updates.lastChecked", { when: relativeTime(new Date(lastChecked).toISOString()) })
                : "";
  return (
    <div className="space-y-2">
      <div className="flex items-center justify-between gap-6 rounded-md px-1 py-2">
        <div>
          <div className="text-[13px]">{t("updates.autoLabel")}</div>
          <div className="text-[11px] text-fg-subtle">{t("updates.autoHint")}</div>
        </div>
        <Switch checked={auto} onCheckedChange={(v) => void setSetting(AUTO_SETTING, v)} aria-label={t("updates.autoLabel")} />
      </div>
      <div className="flex items-center justify-between gap-6 rounded-md px-1 py-2">
        <div>
          <div className="text-[13px]">{t("updates.current", { version: version ?? "—" })}</div>
          {line && <div className={status === "error" ? "text-[11px] text-danger" : "text-[11px] text-fg-subtle"}>{line}</div>}
        </div>
        <div className="flex gap-2">
          {pending ? (
            <Button size="sm" variant="primary" onClick={() => void installAndRestart()}>
              <RefreshCw /> {t("updates.restart")}
            </Button>
          ) : (
            <Button size="sm" loading={status === "checking" || status === "downloading"} onClick={() => void checkForUpdate(true)}>
              {t("updates.checkNow")}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

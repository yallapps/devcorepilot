import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { UpdatesSetting } from "../components/UpdateBanner";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { DatabaseBackup, FolderOpen, Moon, Monitor, Sun } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { ProviderSetup } from "./Provider";
import { Button, Card, Input, Kbd, PageHeader, Select, Switch } from "../components/ui";
import { CodexHooksSetting } from "../components/CodexHooks";
import { SecretsSettings } from "../components/SecretsSettings";
import { MemoryConsentDialog } from "../components/memory/MemoryConsent";
import { api, errorMessage, isTauri } from "../lib/api";
import type { AiMemoryStatus } from "../lib/types";
import { cn } from "../lib/utils";
import { LANGUAGE_SETTING, type MessageKey, useT, dateLocale } from "../i18n";
import { useApp } from "../stores/app";
import { TerminalFontSetting } from "../components/TerminalFontSetting";

function Section({ id, title, description, children }: { id: string; title: string; description?: string; children: ReactNode }) {
  return (
    <section id={id} className="grid gap-4 border-b border-border py-7 lg:grid-cols-[240px_minmax(0,1fr)]">
      <div>
        <h2 className="text-[13px] font-semibold">{title}</h2>
        {description && <p className="mt-1 text-xs text-fg-muted">{description}</p>}
      </div>
      <div className="space-y-1">{children}</div>
    </section>
  );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 rounded-md px-1 py-2">
      <div>
        <div className="text-[13px]">{label}</div>
        {hint && <div className="text-[11px] text-fg-subtle">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

export const shortcuts: { keys: string; action: MessageKey }[] = [
  { keys: "Ctrl/⌘ N", action: "settings.shortcuts.newSession" },
  { keys: "Ctrl/⌘ B", action: "settings.shortcuts.sidebar" },
  { keys: "Ctrl/⌘ J", action: "settings.shortcuts.details" },
  { keys: "Ctrl/⌘ 1 · 2 · 4", action: "settings.shortcuts.layout" },
  { keys: "Ctrl/⌘ Shift F", action: "settings.shortcuts.search" },
  { keys: "Ctrl/⌘ Shift C / V", action: "settings.shortcuts.copyPaste" },
  { keys: "Ctrl/⌘ ,", action: "settings.shortcuts.settings" },
];

/** AI memory: off by default; turning it on requires explicit consent. */
function MemorySettings() {
  const t = useT();
  const { settings, setSetting, toast } = useApp();
  const [status, setStatus] = useState<AiMemoryStatus | null>(null);
  const [consent, setConsent] = useState(false);
  useEffect(() => {
    if (isTauri) void api.aiMemoryStatus().then(setStatus).catch(() => {});
  }, []);
  const bool = (k: string) => (settings[k] === undefined ? true : Boolean(settings[k]));
  const on = Boolean(status?.enabled);
  return (
    <Section id="memory" title={t("settings.memory.title")} description={t("settings.memory.description")}>
      <Field
        label={t("settings.memory.title")}
        hint={
          on && status?.consentAt
            ? t("settings.memory.onSince", { date: new Date(status.consentAt).toLocaleString(dateLocale()) })
            : t("settings.memory.hint")
        }
      >
        <Switch
          checked={on}
          onCheckedChange={async (v) => {
            if (v) return setConsent(true);
            try {
              setStatus(await api.aiMemorySetEnabled(false, false));
            } catch (e) {
              toast({ kind: "error", title: t("settings.memory.notChanged"), body: errorMessage(e) });
            }
          }}
        />
      </Field>
      {on && (
        <>
          <Field label={t("settings.memory.auto")} hint={t("settings.memory.autoHint")}>
            <Switch checked={bool("memory.ai.auto")} onCheckedChange={(v) => void setSetting("memory.ai.auto", v)} />
          </Field>
          <Field label={t("settings.memory.inject")} hint={t("settings.memory.injectHint")}>
            <Switch checked={bool("memory.ai.inject")} onCheckedChange={(v) => void setSetting("memory.ai.inject", v)} />
          </Field>
          <Field label={t("settings.memory.mcp")} hint={t("settings.memory.mcpHint")}>
            <Switch checked={bool("memory.mcp")} onCheckedChange={(v) => void setSetting("memory.mcp", v)} />
          </Field>
          <Field label={t("settings.memory.claudeModel")}>
            <Input className="w-40" placeholder="haiku" value={String(settings["memory.ai.claudeModel"] ?? "")} onChange={(e) => void setSetting("memory.ai.claudeModel", e.target.value)} />
          </Field>
          <Field label={t("settings.memory.codexModel")} hint={t("settings.memory.codexModelHint")}>
            <Input className="w-40" placeholder="default" value={String(settings["memory.ai.codexModel"] ?? "")} onChange={(e) => void setSetting("memory.ai.codexModel", e.target.value)} />
          </Field>
        </>
      )}
      <MemoryConsentDialog open={consent} onOpenChange={setConsent} onEnabled={setStatus} />
    </Section>
  );
}

/** Where sessions actually live right now (measured, from the backend). */
function PersistenceStatus() {
  const t = useT();
  const info = useApp((s) => s.info);
  if (!info) return null;
  const detached = info.sessionBackend === "detached-host";
  return (
    <div className={cn("mb-1 rounded-md border px-3 py-2 text-xs", detached ? "border-border text-fg-muted" : "border-warning/40 text-fg-muted")}>
      {detached ? (
        <><b className="text-fg">{t("settings.behavior.hostActive")}</b> {t("settings.behavior.hostActiveBody")}</>
      ) : (
        <>
          <b className="text-fg">{t("settings.behavior.inApp")}</b> {t("settings.behavior.inAppBody")}
          {info.backendNote && <div className="mt-1 text-fg-subtle">{t("settings.behavior.hostUnavailable", { note: info.backendNote })}</div>}
        </>
      )}
    </div>
  );
}

function AutostartField() {
  const t = useT();
  const toast = useApp((s) => s.toast);
  const [enabled, setEnabled] = useState<boolean | null>(null);
  useEffect(() => {
    if (!isTauri) return;
    api.autostartGet().then(setEnabled).catch(() => setEnabled(false));
  }, []);
  return (
    <Field label={t("settings.behavior.autostart")} hint={t("settings.behavior.autostartHint")}>
      <Switch
        checked={Boolean(enabled)}
        disabled={enabled === null}
        onCheckedChange={async (v) => {
          try {
            setEnabled(await api.autostartSet(v));
          } catch (e) {
            toast({ kind: "error", title: t("settings.behavior.autostartError"), body: errorMessage(e) });
          }
        }}
      />
    </Field>
  );
}

export function SettingsPage() {
  const t = useT();
  const { theme, setTheme, settings, setSetting, info, toast } = useApp();
  const bool = (k: string, d = true) => (settings[k] === undefined ? d : Boolean(settings[k]));
  const toggle = (k: string, d = true) => <Switch checked={bool(k, d)} onCheckedChange={(v) => void setSetting(k, v)} />;

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title={t("settings.title")} subtitle={t("settings.subtitle")} />
      <div className="px-8 pb-16">
        <Section id="appearance" title={t("settings.appearance.title")} description={t("settings.appearance.description")}>
          <div className="flex gap-2 py-2">
            {([
              ["dark", <Moon key="d" />, t("settings.appearance.dark")],
              ["light", <Sun key="l" />, t("settings.appearance.light")],
              ["system", <Monitor key="s" />, t("settings.appearance.system")],
            ] as const).map(([id, icon, label]) => (
              <button key={id} onClick={() => setTheme(id)} className={cn("flex w-28 flex-col items-center gap-2 rounded-lg border p-3 text-xs [&_svg]:size-4", theme === id ? "border-accent bg-accent-soft text-fg" : "border-border text-fg-muted hover:border-border-strong")}>
                {icon}
                {label}
              </button>
            ))}
          </div>
          <Field label={t("settings.language")}>
            <Select className="w-44" value={String(settings[LANGUAGE_SETTING] ?? "system")} onChange={(e) => void setSetting(LANGUAGE_SETTING, e.target.value)}>
              <option value="system">{t("settings.language.system")}</option>
              <option value="en">English</option>
              <option value="fr">Français</option>
            </Select>
          </Field>
        </Section>

        <Section id="terminal" title={t("settings.terminal.title")} description={t("settings.terminal.description")}>
          <TerminalFontSetting />
          <Field label={t("settings.terminal.fontSize")}>
            <Select className="w-24" value={String(settings["terminal.fontSize"] ?? 13)} onChange={(e) => void setSetting("terminal.fontSize", Number(e.target.value))}>
              {[11, 12, 13, 14, 15, 16, 18].map((n) => <option key={n} value={n}>{n}px</option>)}
            </Select>
          </Field>
          <Field label={t("settings.terminal.scrollback")} hint={t("settings.terminal.scrollbackHint")}>
            <Input type="number" className="w-28" min={1000} max={100000} step={1000} value={Number(settings["terminal.scrollback"] ?? 10000)} onChange={(e) => void setSetting("terminal.scrollback", Math.min(100000, Math.max(1000, Number(e.target.value) || 10000)))} />
          </Field>
        </Section>

        <Section id="agents" title={t("settings.agents.title")} description={t("settings.agents.description")}>
          <div className="space-y-6">
            <div><div className="mb-2 text-xs font-medium text-fg-muted">Claude Code</div><ProviderSetup id="claude-code" /></div>
            <div><div className="mb-2 text-xs font-medium text-fg-muted">Codex</div><ProviderSetup id="codex" /><div className="mt-3"><CodexHooksSetting /></div></div>
            <div><div className="mb-2 text-xs font-medium text-fg-muted">Gemini CLI</div><ProviderSetup id="gemini" /></div>
            <div><div className="mb-2 text-xs font-medium text-fg-muted">OpenCode</div><ProviderSetup id="opencode" /></div>
          </div>
        </Section>

        <Section id="notifications" title={t("settings.notifications.title")} description={t("settings.notifications.description")}>
          <Field label={t("settings.notifications.enable")}>{toggle("notifications.enabled")}</Field>
          <Field label={t("settings.notifications.needsInput")} hint={t("settings.notifications.needsInputHint")}>{toggle("notifications.needsInput")}</Field>
          <Field label={t("settings.notifications.turnComplete")} hint={t("settings.notifications.turnCompleteHint")}>{toggle("notifications.turnComplete")}</Field>
          <Field label={t("settings.notifications.failures")}>{toggle("notifications.failures")}</Field>
          <Field label={t("settings.notifications.sessionFinished")}>{toggle("notifications.sessionFinished")}</Field>
          <Field label={t("settings.notifications.contextHigh")}>{toggle("notifications.contextHigh")}</Field>
          <Field label={t("settings.notifications.onlyUnfocused")}>{toggle("notifications.onlyWhenUnfocused")}</Field>
          <Field label={t("settings.notifications.sound")} hint={t("settings.notifications.soundHint")}>{toggle("notifications.sound", false)}</Field>
          <Field label={t("settings.notifications.group")} hint={t("settings.notifications.groupHint")}>
            {toggle("notifications.group")}
          </Field>
          <p className="px-1 pt-1 text-[11px] text-fg-subtle">{t("settings.notifications.footer")}</p>
        </Section>

        <MemorySettings />

        <Section id="usage" title={t("settings.usage.title")} description={t("settings.usage.description")}>
          <Field
            label={t("settings.usage.capture")}
            hint={t("settings.usage.captureHint")}
          >
            {toggle("usage.captureStatusline")}
          </Field>
          <Field label={t("settings.usage.pauseAt")} hint={t("settings.usage.pauseAtHint")}>
            <Select
              className="w-28"
              value={String(settings["usage.pauseAtPercent"] ?? 0)}
              onChange={async (e) => {
                await setSetting("usage.pauseAtPercent", Number(e.target.value));
                void useApp.getState().refreshQuota();
              }}
            >
              <option value="0">{t("common.off")}</option>
              {[80, 90, 95, 99].map((n) => <option key={n} value={n}>{n}%</option>)}
            </Select>
          </Field>
          <Field label={t("settings.usage.contextWarn")} hint={t("settings.usage.contextWarnHint")}>
            <Select
              className="w-28"
              aria-label={t("settings.usage.contextWarn")}
              value={String(settings["usage.contextWarnPercent"] ?? 80)}
              onChange={(e) => void setSetting("usage.contextWarnPercent", Number(e.target.value))}
            >
              <option value="0">{t("common.off")}</option>
              {[70, 80, 90].map((n) => <option key={n} value={n}>{n}%</option>)}
            </Select>
          </Field>
        </Section>

        <Section id="behavior" title={t("settings.behavior.title")}>
          <PersistenceStatus />
          <Field label={t("settings.behavior.persistent")} hint={t("settings.behavior.persistentHint")}>
            {toggle("sessions.persistent")}
          </Field>
          <Field label={t("settings.behavior.restore")} hint={t("settings.behavior.restoreHint")}>
            {toggle("sessions.restoreAfterRestart", false)}
          </Field>
          <AutostartField />
          <Field label={t("settings.behavior.closeToTray")} hint={t("settings.behavior.closeToTrayHint")}>
            {toggle("behavior.closeToTray")}
          </Field>
          <Field label={t("settings.behavior.startupPage")}>
            <Select className="w-40" value={String(settings["startup.page"] ?? "dashboard")} onChange={(e) => void setSetting("startup.page", e.target.value)}>
              <option value="dashboard">{t("settings.behavior.pageDashboard")}</option>
              <option value="workspace">{t("settings.behavior.pageWorkspace")}</option>
              <option value="sessions">{t("settings.behavior.pageSessions")}</option>
            </Select>
          </Field>
        </Section>

        <Section
          id="secrets"
          title={t("settings.secrets.title")}
          description={t("settings.secrets.description")}
        >
          <SecretsSettings />
        </Section>

        <Section id="data" title={t("settings.data.title")} description={t("settings.data.description")}>
          <Card className="space-y-1 p-3 text-xs">
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">{t("settings.data.database")}</span><span className="selectable truncate">{info?.dbPath}</span></div>
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">{t("settings.data.schemaVersion")}</span><span>{info?.schemaVersion}</span></div>
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">{t("settings.data.dataFolder")}</span><span className="selectable truncate">{info?.dataDir}</span></div>
          </Card>
          <div className="flex gap-2 pt-2">
            <Button
              size="sm"
              onClick={async () => {
                const dir = await openDialog({ directory: true, title: t("settings.data.chooseFolder") });
                if (typeof dir !== "string") return;
                try {
                  const path = await api.dbBackup(dir);
                  toast({ kind: "success", title: t("settings.data.backupCreated"), body: path });
                } catch (e) {
                  toast({ kind: "error", title: t("settings.data.backupFailed"), body: errorMessage(e) });
                }
              }}
            >
              <DatabaseBackup /> {t("settings.data.backup")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => info?.dbPath && void revealItemInDir(info.dbPath).catch(() => {})}>
              <FolderOpen /> {t("settings.data.reveal")}
            </Button>
          </div>
          <p className="pt-2 text-[11px] text-fg-subtle">{t("settings.data.note")}</p>
        </Section>

        <Section id="shortcuts" title={t("settings.shortcuts.title")}>
          <Card className="overflow-hidden">
            {shortcuts.map((s) => (
              <div key={s.action} className="flex items-center justify-between border-b border-border px-3 py-2 text-xs last:border-b-0">
                <span className="text-fg-muted">{t(s.action)}</span>
                <Kbd>{s.keys}</Kbd>
              </div>
            ))}
          </Card>
        </Section>

        <Section id="updates" title={t("updates.sectionTitle")} description={t("updates.sectionDescription")}>
          <UpdatesSetting />
        </Section>

        <Section id="about" title={t("settings.about.title")}>
          <div className="text-xs text-fg-muted">
            DevCorePilot {info?.version} — © 2026 YallApps · {info?.platform}/{info?.arch} · {info?.gitVersion ?? t("settings.about.gitNotFound")}
          </div>
        </Section>
      </div>
    </div>
  );
}

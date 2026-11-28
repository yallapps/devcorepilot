import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { DatabaseBackup, FolderOpen, Moon, Monitor, Sun } from "lucide-react";
import type { ReactNode } from "react";
import { ProviderSetup } from "./Provider";
import { Button, Card, Input, Kbd, PageHeader, Select, Switch } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import { cn } from "../lib/utils";
import { useApp } from "../stores/app";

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

export const shortcuts: { keys: string; action: string }[] = [
  { keys: "Ctrl/⌘ N", action: "New session" },
  { keys: "Ctrl/⌘ B", action: "Toggle sidebar" },
  { keys: "Ctrl/⌘ J", action: "Toggle details panel" },
  { keys: "Ctrl/⌘ 1 · 2 · 4", action: "Workspace layout: single, two, four panels" },
  { keys: "Ctrl/⌘ Shift F", action: "Search terminal output" },
  { keys: "Ctrl/⌘ Shift C / V", action: "Copy / paste in terminal" },
  { keys: "Ctrl/⌘ ,", action: "Settings" },
];

export function SettingsPage() {
  const { theme, setTheme, settings, setSetting, info, toast } = useApp();
  const bool = (k: string, d = true) => (settings[k] === undefined ? d : Boolean(settings[k]));
  const toggle = (k: string, d = true) => <Switch checked={bool(k, d)} onCheckedChange={(v) => void setSetting(k, v)} />;

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader title="Settings" subtitle="Stored locally in DevCorePilot's SQLite database." />
      <div className="px-8 pb-16">
        <Section id="appearance" title="Appearance" description="Dark is the default. Language: English (more languages planned).">
          <div className="flex gap-2 py-2">
            {([
              ["dark", <Moon key="d" />, "Dark"],
              ["light", <Sun key="l" />, "Light"],
              ["system", <Monitor key="s" />, "System"],
            ] as const).map(([id, icon, label]) => (
              <button key={id} onClick={() => setTheme(id)} className={cn("flex w-28 flex-col items-center gap-2 rounded-lg border p-3 text-xs [&_svg]:size-4", theme === id ? "border-accent bg-accent-soft text-fg" : "border-border text-fg-muted hover:border-border-strong")}>
                {icon}
                {label}
              </button>
            ))}
          </div>
        </Section>

        <Section id="terminal" title="Terminal" description="Applies to all integrated terminals.">
          <Field label="Font size">
            <Select className="w-24" value={String(settings["terminal.fontSize"] ?? 13)} onChange={(e) => void setSetting("terminal.fontSize", Number(e.target.value))}>
              {[11, 12, 13, 14, 15, 16, 18].map((n) => <option key={n} value={n}>{n}px</option>)}
            </Select>
          </Field>
          <Field label="Scrollback lines" hint="Applies to newly opened terminals">
            <Input type="number" className="w-28" min={1000} max={100000} step={1000} value={Number(settings["terminal.scrollback"] ?? 10000)} onChange={(e) => void setSetting("terminal.scrollback", Math.min(100000, Math.max(1000, Number(e.target.value) || 10000)))} />
          </Field>
        </Section>

        <Section id="agents" title="Agents" description="Executable paths, launch arguments and detected capabilities.">
          <div className="space-y-6">
            <div><div className="mb-2 text-xs font-medium text-fg-muted">Claude Code</div><ProviderSetup id="claude-code" /></div>
            <div><div className="mb-2 text-xs font-medium text-fg-muted">Codex</div><ProviderSetup id="codex" /></div>
          </div>
        </Section>

        <Section id="notifications" title="Notifications" description="Native OS notifications, triggered only by documented provider events or process exit.">
          <Field label="Enable notifications">{toggle("notifications.enabled")}</Field>
          <Field label="Agent needs input" hint="Permission prompts and questions">{toggle("notifications.needsInput")}</Field>
          <Field label="Task complete" hint="The agent finished a turn">{toggle("notifications.turnComplete")}</Field>
          <Field label="Failures and crashes">{toggle("notifications.failures")}</Field>
          <Field label="Session ended">{toggle("notifications.sessionFinished")}</Field>
          <Field label="Only when DevCorePilot is not focused">{toggle("notifications.onlyWhenUnfocused")}</Field>
        </Section>

        <Section id="behavior" title="Session behavior & startup">
          <Field label="Closing the window hides DevCorePilot" hint="Sessions keep running in the background; quit from the tray icon. When off, closing asks to quit.">
            {toggle("behavior.closeToTray")}
          </Field>
          <Field label="Open on startup">
            <Select className="w-40" value={String(settings["startup.page"] ?? "dashboard")} onChange={(e) => void setSetting("startup.page", e.target.value)}>
              <option value="dashboard">Dashboard</option>
              <option value="workspace">Workspace</option>
              <option value="sessions">All sessions</option>
            </Select>
          </Field>
        </Section>

        <Section id="data" title="Data & backup" description="Everything stays on this computer. No account, no telemetry.">
          <Card className="space-y-1 p-3 text-xs">
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">Database</span><span className="selectable truncate">{info?.dbPath}</span></div>
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">Schema version</span><span>{info?.schemaVersion}</span></div>
            <div className="flex justify-between gap-4"><span className="text-fg-subtle">Data folder</span><span className="selectable truncate">{info?.dataDir}</span></div>
          </Card>
          <div className="flex gap-2 pt-2">
            <Button
              size="sm"
              onClick={async () => {
                const dir = await openDialog({ directory: true, title: "Choose a backup folder" });
                if (typeof dir !== "string") return;
                try {
                  const path = await api.dbBackup(dir);
                  toast({ kind: "success", title: "Backup created", body: path });
                } catch (e) {
                  toast({ kind: "error", title: "Backup failed", body: errorMessage(e) });
                }
              }}
            >
              <DatabaseBackup /> Back up database…
            </Button>
            <Button size="sm" variant="ghost" onClick={() => info?.dbPath && void revealItemInDir(info.dbPath).catch(() => {})}>
              <FolderOpen /> Reveal data folder
            </Button>
          </div>
          <p className="pt-2 text-[11px] text-fg-subtle">A backup is also written automatically before any database migration. To restore, quit DevCorePilot and replace the database file with a backup.</p>
        </Section>

        <Section id="shortcuts" title="Keyboard shortcuts">
          <Card className="overflow-hidden">
            {shortcuts.map((s) => (
              <div key={s.action} className="flex items-center justify-between border-b border-border px-3 py-2 text-xs last:border-b-0">
                <span className="text-fg-muted">{s.action}</span>
                <Kbd>{s.keys}</Kbd>
              </div>
            ))}
          </Card>
        </Section>

        <Section id="about" title="About">
          <div className="text-xs text-fg-muted">
            DevCorePilot {info?.version} — © 2026 YallApps · {info?.platform}/{info?.arch} · {info?.gitVersion ?? "git not found"}
          </div>
        </Section>
      </div>
    </div>
  );
}

import { copyText } from "../lib/clipboard";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, CircleDashed, Copy, ExternalLink, FileSearch, Plus, RefreshCw, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { ProviderMark } from "../components/badges";
import { Button, Card, Input, Label, PageHeader, SectionTitle, Switch } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import type { ProviderId } from "../lib/types";
import { SessionList } from "./Sessions";
import { useApp } from "../stores/app";

function Check({ ok, label, detail }: { ok: boolean | null; label: string; detail?: string }) {
  return (
    <div className="flex items-start gap-2 py-1.5 text-xs">
      {ok === null ? <CircleDashed className="mt-0.5 size-3.5 text-fg-subtle" /> : ok ? <CheckCircle2 className="mt-0.5 size-3.5 text-success" /> : <XCircle className="mt-0.5 size-3.5 text-danger" />}
      <div>
        <div className="text-fg">{label}</div>
        {detail && <div className="selectable text-fg-subtle">{detail}</div>}
      </div>
    </div>
  );
}

export function ProviderSetup({ id }: { id: ProviderId }) {
  const { providers, detections, detecting, detectProviders, loadProviders, toast, info } = useApp();
  const entry = providers.find((p) => p.info.id === id);
  const det = detections[id];
  const [path, setPath] = useState(entry?.config.customPath ?? "");
  const [args, setArgs] = useState((entry?.config.extraArgs ?? []).join(" "));
  useEffect(() => {
    setPath(entry?.config.customPath ?? "");
    setArgs((entry?.config.extraArgs ?? []).join(" "));
  }, [entry?.config.customPath, entry?.config.extraArgs]);
  if (!entry) return null;
  const { info: pinfo, config } = entry;
  const platform = info?.platform === "windows" ? "windows" : info?.platform === "macos" ? "macos" : "linux";
  const steps = pinfo.installInstructions.filter((s) => s.platform === platform || s.platform === "any");

  const save = async (patch: Partial<typeof config>) => {
    try {
      await api.providerConfigSet({ ...config, ...patch });
      await loadProviders();
      await detectProviders();
      toast({ kind: "success", title: `${pinfo.displayName} configuration saved` });
    } catch (e) {
      toast({ kind: "error", title: "Configuration not saved", body: errorMessage(e) });
    }
  };

  const caps = pinfo.capabilities;
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <Card className="p-4">
        <SectionTitle action={<Button size="sm" variant="ghost" loading={detecting} onClick={() => void detectProviders()}><RefreshCw /> Re-detect</Button>}>Installation</SectionTitle>
        <Check ok={det ? det.installed : null} label={det?.installed ? `Installed — version ${det.version}` : det ? "Not detected" : "Detecting…"} detail={det?.path ?? det?.error ?? undefined} />
        {det?.source && <Check ok label={`Found via ${det.source === "custom" ? "custom path" : det.source === "path" ? "PATH" : "standard install location"}`} />}
        <Check
          ok={det?.authConfigured ?? null}
          label={det?.authConfigured ? "Credentials found" : "Credentials not verified"}
          detail={det?.authConfigured ? "Managed by the CLI itself. DevCorePilot never reads or stores them." : "Sign in from the CLI (it opens its own login flow on first launch). Some platforms keep credentials in the system keychain, which DevCorePilot does not inspect."}
        />
        {det && !det.installed && (
          <div className="mt-3 space-y-2">
            <div className="text-xs text-fg-muted">Install {pinfo.displayName} with one of the official methods:</div>
            {steps.map((s) => (
              <div key={s.command} className="flex items-center gap-2 rounded-md border border-border bg-bg-subtle px-2.5 py-1.5">
                <code className="selectable flex-1 truncate font-mono text-[11.5px]">{s.command}</code>
                <button aria-label="Copy command" className="text-fg-subtle hover:text-fg" onClick={() => void copyText(s.command)}><Copy className="size-3.5" /></button>
              </div>
            ))}
          </div>
        )}
        <Button className="mt-3" size="sm" variant="ghost" onClick={() => void openUrl(pinfo.docsUrl)}>
          <ExternalLink /> Official documentation
        </Button>
      </Card>

      <Card className="p-4">
        <SectionTitle>Configuration</SectionTitle>
        <div className="space-y-3">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-xs font-medium">Enabled</div>
              <div className="text-[11px] text-fg-subtle">Allow launching {pinfo.displayName} sessions.</div>
            </div>
            <Switch checked={config.enabled} onCheckedChange={(v) => void save({ enabled: v })} />
          </div>
          <div>
            <Label hint="leave empty for auto-detection">Executable path</Label>
            <div className="flex gap-2">
              <Input value={path} placeholder={det?.path ?? pinfo.executableName} onChange={(e) => setPath(e.target.value)} />
              <Button
                variant="secondary"
                size="icon"
                aria-label="Browse"
                onClick={async () => {
                  const f = await openDialog({ multiple: false, directory: false, title: `Locate ${pinfo.executableName}` });
                  if (typeof f === "string") setPath(f);
                }}
              >
                <FileSearch />
              </Button>
            </div>
          </div>
          <div>
            <Label hint="space-separated, e.g. --model sonnet">Extra launch arguments</Label>
            <Input value={args} onChange={(e) => setArgs(e.target.value)} />
            <div className="mt-1 text-[11px] text-fg-subtle">Flags that bypass permission prompts are rejected: DevCorePilot never auto-approves agent actions.</div>
          </div>
          <Button size="sm" variant="primary" onClick={() => void save({ customPath: path.trim() || null, extraArgs: args.split(/\s+/).filter(Boolean) })}>
            Save configuration
          </Button>
        </div>
      </Card>

      <Card className="p-4 lg:col-span-2">
        <SectionTitle>Supported capabilities</SectionTitle>
        <div className="grid gap-x-6 sm:grid-cols-2">
          <Check ok={caps.resume} label="Resume stopped sessions" detail={capDetails[id]?.resume} />
          <Check ok={caps.preassignedSessionId} label="Session id known at launch" detail={capDetails[id]?.id} />
          <Check ok={caps.preciseStatus} label="Precise status (working / needs input / ready)" detail={capDetails[id]?.status} />
          <Check ok={caps.permissionRequestEvent} label="Permission request notifications" detail={capDetails[id]?.permission} />
        </div>
      </Card>
    </div>
  );
}

/** How each capability is obtained, per agent (documented options and events only). */
const capDetails: Partial<Record<ProviderId, { resume: string; id: string; status: string; permission: string }>> = {
  "claude-code": {
    resume: "claude --resume <session-id>",
    id: "--session-id <uuid>",
    status: "Documented hooks injected per session via --settings",
    permission: "PermissionRequest / Notification hooks",
  },
  codex: {
    resume: "codex resume <SESSION_ID>",
    id: "Captured from the turn-complete notification, or from the session file (best effort)",
    status: "Only turn completion is reported; other states are estimated",
    permission: "Install DevCorePilot's Codex hooks below, then trust them in Codex (/hooks)",
  },
  gemini: {
    resume: "gemini --resume <session-id>",
    id: "Reported by the SessionStart hook",
    status: "Documented hooks, through a settings file for this session only (GEMINI_CLI_SYSTEM_SETTINGS_PATH)",
    permission: "Notification hook (ToolPermission)",
  },
  opencode: {
    resume: "opencode --session <id> (copy: --fork)",
    id: "Reported by DevCorePilot's plugin once the first message is sent",
    status: "Documented plugin events (session.status / session.idle), plugin loaded for this session only",
    permission: "permission.updated event (observed only, never answered)",
  },
};

export function ProviderPage({ id }: { id: ProviderId }) {
  const { providers, openNewSession, detections } = useApp();
  const entry = providers.find((p) => p.info.id === id);
  const [tab, setTab] = useState<"sessions" | "setup">("sessions");
  useEffect(() => setTab(detections[id]?.installed === false ? "setup" : "sessions"), [id, detections]);
  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={entry?.info.displayName ?? id}
        subtitle={
          <span className="flex items-center gap-2">
            <ProviderMark provider={id} size={16} />
            {detections[id]?.installed ? `v${detections[id]?.version}` : "Not installed"}
            <span className="mx-1 text-fg-subtle">·</span>
            <button className={tab === "sessions" ? "text-fg" : "text-fg-subtle hover:text-fg"} onClick={() => setTab("sessions")}>Sessions</button>
            <button className={tab === "setup" ? "text-fg" : "text-fg-subtle hover:text-fg"} onClick={() => setTab("setup")}>Setup</button>
          </span>
        }
        actions={
          <Button variant="primary" disabled={!detections[id]?.installed} onClick={() => openNewSession({ provider: id })}>
            <Plus /> New {entry?.info.displayName} session
          </Button>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        {tab === "setup" ? (
          <div className="px-8 py-6"><ProviderSetup id={id} /></div>
        ) : (
          <SessionList provider={id} title={`${entry?.info.displayName ?? ""} sessions`} />
        )}
      </div>
    </div>
  );
}

import { copyText } from "../lib/clipboard";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, CircleDashed, Copy, ExternalLink, FileSearch, Plus, RefreshCw, XCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { ProviderMark } from "../components/badges";
import { Button, Card, Input, Label, PageHeader, SectionTitle, Switch } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import { type MessageKey, useT } from "../i18n";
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
  const t = useT();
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
      toast({ kind: "success", title: t("settings.provider.saved", { name: pinfo.displayName }) });
    } catch (e) {
      toast({ kind: "error", title: t("settings.provider.notSaved"), body: errorMessage(e) });
    }
  };

  const caps = pinfo.capabilities;
  const cap = (v: CapText | undefined) => (v === undefined ? undefined : typeof v === "string" ? v : t(v.k));
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <Card className="p-4">
        <SectionTitle action={<Button size="sm" variant="ghost" loading={detecting} onClick={() => void detectProviders()}><RefreshCw /> {t("settings.provider.redetect")}</Button>}>{t("settings.provider.installation")}</SectionTitle>
        <Check ok={det ? det.installed : null} label={det?.installed ? t("settings.provider.installedVersion", { version: det.version ?? "" }) : det ? t("settings.provider.notDetected") : t("common.detecting")} detail={det?.path ?? det?.error ?? undefined} />
        {det?.source && <Check ok label={t(det.source === "custom" ? "settings.provider.foundCustom" : det.source === "path" ? "settings.provider.foundPath" : "settings.provider.foundStandard")} />}
        <Check
          ok={det?.authConfigured ?? null}
          label={det?.authConfigured ? t("settings.provider.credsFound") : t("settings.provider.credsNotVerified")}
          detail={det?.authConfigured ? t("settings.provider.credsFoundDetail") : t("settings.provider.credsNotVerifiedDetail")}
        />
        {det && !det.installed && (
          <div className="mt-3 space-y-2">
            <div className="text-xs text-fg-muted">{t("settings.provider.installWith", { name: pinfo.displayName })}</div>
            {steps.map((s) => (
              <div key={s.command} className="flex items-center gap-2 rounded-md border border-border bg-bg-subtle px-2.5 py-1.5">
                <code className="selectable flex-1 truncate font-mono text-[11.5px]">{s.command}</code>
                <button aria-label={t("settings.provider.copyCommand")} className="text-fg-subtle hover:text-fg" onClick={() => void copyText(s.command)}><Copy className="size-3.5" /></button>
              </div>
            ))}
          </div>
        )}
        <Button className="mt-3" size="sm" variant="ghost" onClick={() => void openUrl(pinfo.docsUrl)}>
          <ExternalLink /> {t("settings.provider.docs")}
        </Button>
      </Card>

      <Card className="p-4">
        <SectionTitle>{t("settings.provider.configuration")}</SectionTitle>
        <div className="space-y-3">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-xs font-medium">{t("settings.provider.enabled")}</div>
              <div className="text-[11px] text-fg-subtle">{t("settings.provider.enabledHint", { name: pinfo.displayName })}</div>
            </div>
            <Switch checked={config.enabled} onCheckedChange={(v) => void save({ enabled: v })} />
          </div>
          <div>
            <Label hint={t("settings.provider.exePathHint")}>{t("settings.provider.exePath")}</Label>
            <div className="flex gap-2">
              <Input value={path} placeholder={det?.path ?? pinfo.executableName} onChange={(e) => setPath(e.target.value)} />
              <Button
                variant="secondary"
                size="icon"
                aria-label={t("settings.provider.browse")}
                onClick={async () => {
                  const f = await openDialog({ multiple: false, directory: false, title: t("settings.provider.locate", { name: pinfo.executableName }) });
                  if (typeof f === "string") setPath(f);
                }}
              >
                <FileSearch />
              </Button>
            </div>
          </div>
          <div>
            <Label hint={t("settings.provider.extraArgsHint")}>{t("settings.provider.extraArgs")}</Label>
            <Input value={args} onChange={(e) => setArgs(e.target.value)} />
            <div className="mt-1 text-[11px] text-fg-subtle">{t("settings.provider.extraArgsNote")}</div>
          </div>
          <Button size="sm" variant="primary" onClick={() => void save({ customPath: path.trim() || null, extraArgs: args.split(/\s+/).filter(Boolean) })}>
            {t("settings.provider.saveConfig")}
          </Button>
        </div>
      </Card>

      <Card className="p-4 lg:col-span-2">
        <SectionTitle>{t("settings.provider.capabilities")}</SectionTitle>
        <div className="grid gap-x-6 sm:grid-cols-2">
          <Check ok={caps.resume} label={t("settings.provider.capResume")} detail={cap(capDetails[id]?.resume)} />
          <Check ok={caps.preassignedSessionId} label={t("settings.provider.capId")} detail={cap(capDetails[id]?.id)} />
          <Check ok={caps.preciseStatus} label={t("settings.provider.capStatus")} detail={cap(capDetails[id]?.status)} />
          <Check ok={caps.permissionRequestEvent} label={t("settings.provider.capPermission")} detail={cap(capDetails[id]?.permission)} />
        </div>
      </Card>
    </div>
  );
}

/** A capability detail: a raw string (CLI command, kept as is) or a translated sentence. */
type CapText = string | { k: MessageKey };
const k = (key: MessageKey): CapText => ({ k: key });

/** How each capability is obtained, per agent (documented options and events only). */
const capDetails: Partial<Record<ProviderId, { resume: CapText; id: CapText; status: CapText; permission: CapText }>> = {
  "claude-code": {
    resume: "claude --resume <session-id>",
    id: "--session-id <uuid>",
    status: k("settings.provider.cap.claude.status"),
    permission: k("settings.provider.cap.claude.permission"),
  },
  codex: {
    resume: "codex resume <SESSION_ID>",
    id: k("settings.provider.cap.codex.id"),
    status: k("settings.provider.cap.codex.status"),
    permission: k("settings.provider.cap.codex.permission"),
  },
  gemini: {
    resume: "gemini --resume <session-id>",
    id: k("settings.provider.cap.gemini.id"),
    status: k("settings.provider.cap.gemini.status"),
    permission: k("settings.provider.cap.gemini.permission"),
  },
  opencode: {
    resume: "opencode --session <id> (copy: --fork)",
    id: k("settings.provider.cap.opencode.id"),
    status: k("settings.provider.cap.opencode.status"),
    permission: k("settings.provider.cap.opencode.permission"),
  },
};

export function ProviderPage({ id }: { id: ProviderId }) {
  const t = useT();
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
            {detections[id]?.installed ? `v${detections[id]?.version}` : t("common.notInstalled")}
            <span className="mx-1 text-fg-subtle">·</span>
            <button className={tab === "sessions" ? "text-fg" : "text-fg-subtle hover:text-fg"} onClick={() => setTab("sessions")}>{t("settings.provider.tabSessions")}</button>
            <button className={tab === "setup" ? "text-fg" : "text-fg-subtle hover:text-fg"} onClick={() => setTab("setup")}>{t("settings.provider.tabSetup")}</button>
          </span>
        }
        actions={
          <Button variant="primary" disabled={!detections[id]?.installed} onClick={() => openNewSession({ provider: id })}>
            <Plus /> {t("settings.provider.newSession", { name: entry?.info.displayName ?? "" })}
          </Button>
        }
      />
      <div className="min-h-0 flex-1 overflow-y-auto">
        {tab === "setup" ? (
          <div className="px-8 py-6"><ProviderSetup id={id} /></div>
        ) : (
          <SessionList provider={id} title={t("settings.provider.sessionsTitle", { name: entry?.info.displayName ?? "" })} />
        )}
      </div>
    </div>
  );
}

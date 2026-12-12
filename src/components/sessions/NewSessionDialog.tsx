import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, FolderOpen, Rocket } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useT, dateLocale } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { LaunchOptions, MemoryPreview, ProviderId, SecretInfo, SessionTemplate, ShellInfo, Worktree } from "../../lib/types";
import { secretsFor } from "../SecretsSettings";
import { AGENTS, basename, cn, providerMeta, samePath } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { modeOf } from "../../lib/mode";
import { ProviderMark } from "../badges";
import { Button, Dialog, Input, Label, Select, Textarea } from "../ui";
import { ClaudeLaunchOptions, emptyLaunch, hasLaunchOptions } from "./ClaudeLaunchOptions";

const NEW_WORKTREE = "__new_worktree__";

/** Default branch for a new session worktree: `dcp/<session name>` or `dcp/session-<date>`. */
export function defaultBranch(name: string, now = new Date()): string {
  const slug = name.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40);
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}`;
  return `dcp/${slug || `session-${stamp}`}`;
}

export function NewSessionDialog() {
  const t = useT();
  const { newSessionOpen, newSessionDefaults: d, closeNewSession, projects, detections, sessions, upsertSession, upsertProject, openInWorkspace, toast, navigate } = useApp();
  const [provider, setProvider] = useState<ProviderId>("claude-code");
  const [projectId, setProjectId] = useState<string>("");
  const [worktree, setWorktree] = useState<string>("");
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  // A.6: a new worktree on its own branch, created when the session starts.
  const [isRepo, setIsRepo] = useState(false);
  const [baseBranch, setBaseBranch] = useState<string | null>(null);
  const [newBranch, setNewBranch] = useState("");
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [launchOpts, setLaunchOpts] = useState<LaunchOptions>(emptyLaunch());

  useEffect(() => {
    if (!newSessionOpen) return;
    const installed = (p: ProviderId) => detections[p]?.installed;
    // Claude mode: Claude Code directly, no agent choice (an explicit default, e.g. a handoff, still wins).
    const claudeMode = modeOf(useApp.getState().settings) === "claude";
    setProvider(d.provider ?? (claudeMode ? "claude-code" : AGENTS.find((p) => installed(p)) ?? "claude-code"));
    setProjectId(d.projectId ?? projects[0]?.id ?? "");
    setWorktree(d.worktreePath ?? "");
    setName(d.name ?? "");
    setPrompt(d.initialPrompt ?? "");
    setLaunchOpts(emptyLaunch());
  }, [newSessionOpen]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setWorktrees([]);
    setIsRepo(false);
    setBaseBranch(null);
    if (!projectId || !newSessionOpen) return;
    api.gitOverview(projectId).then((o) => {
      setWorktrees(o.worktrees.filter((w) => !w.isMain));
      setIsRepo(o.isRepo && Boolean(o.status?.head));
      setBaseBranch(o.status?.branch ?? null);
    }, () => {});
  }, [projectId, newSessionOpen]);

  const project = projects.find((p) => p.id === projectId);
  const creatingWorktree = worktree === NEW_WORKTREE;
  const cwd = creatingWorktree ? "" : worktree || project?.path || "";
  const conflicts = useMemo(
    () => Object.values(sessions).filter((s) => s.live && !s.archived && cwd && samePath(s.cwd, cwd)),
    [sessions, cwd],
  );
  const isShell = provider === "shell";
  // Claude mode: the agent is Claude Code, the picker is not shown.
  const claudeOnly = useApp((s) => modeOf(s.settings) === "claude") && provider === "claude-code";
  const det = isShell ? undefined : detections[provider];

  // Plain terminals (B.5): shells installed on this computer.
  const [shells, setShells] = useState<ShellInfo[]>([]);
  const [shellId, setShellId] = useState("");
  useEffect(() => {
    if (!newSessionOpen) return;
    api.shellsList().then((v) => {
      setShells(v);
      setShellId((cur) => (cur && v.some((s) => s.id === cur) ? cur : v.find((s) => s.default)?.id ?? v[0]?.id ?? ""));
    }, () => setShells([]));
  }, [newSessionOpen]);

  // Session templates (folder, agent, name, first prompt, group).
  const [templates, setTemplates] = useState<SessionTemplate[]>([]);
  const [templateId, setTemplateId] = useState("");
  useEffect(() => {
    setTemplateId("");
    if (newSessionOpen) api.templatesList().then(setTemplates, () => {});
  }, [newSessionOpen]);
  const applyTemplate = (id: string) => {
    setTemplateId(id);
    const tpl = templates.find((x) => x.id === id);
    if (!tpl) return;
    setProvider(tpl.provider);
    if (tpl.projectId && projects.some((p) => p.id === tpl.projectId)) {
      setProjectId(tpl.projectId);
      setWorktree("");
    }
    setName(tpl.sessionName ?? "");
    setPrompt(tpl.initialPrompt ?? "");
    setLaunchOpts(tpl.launch ? { ...emptyLaunch(), ...tpl.launch } : emptyLaunch());
  };

  // Vault secrets this session will receive (names only).
  const [allSecrets, setAllSecrets] = useState<SecretInfo[]>([]);
  useEffect(() => {
    if (newSessionOpen) api.secretsList().then(setAllSecrets, () => setAllSecrets([]));
  }, [newSessionOpen]);
  const injected = secretsFor(allSecrets, projectId || null);

  // AI memory offered to this session (only when enabled with consent; Claude Code only).
  const [memory, setMemory] = useState<MemoryPreview | null>(null);
  const [includeMemory, setIncludeMemory] = useState(true);
  const [showMemory, setShowMemory] = useState(false);
  useEffect(() => {
    setMemory(null);
    setIncludeMemory(true);
    const where = cwd || project?.path;
    if (!newSessionOpen || !where || provider !== "claude-code") return;
    api.aiMemoryPreview(where, projectId || undefined).then(setMemory, () => {});
  }, [newSessionOpen, cwd, projectId, provider]);

  const addFolder = async () => {
    const dir = await openDialog({ directory: true, multiple: false, title: t("sessions.new.chooseFolderTitle") });
    if (typeof dir !== "string") return;
    // A folder that is already a project is simply selected (its worktree choice is reset).
    const select = (id: string) => {
      setProjectId(id);
      setWorktree("");
    };
    const known = projects.find((p) => samePath(p.path, dir));
    if (known) return select(known.id);
    try {
      const p = await api.projectAdd(dir);
      upsertProject(p);
      select(p.id);
    } catch (e) {
      // Registered under another spelling of the same folder (the backend stores the resolved path).
      await useApp.getState().loadProjects().catch(() => {});
      const again = useApp.getState().projects.find((p) => samePath(p.path, dir));
      if (again) return select(again.id);
      toast({ kind: "error", title: t("sessions.new.projectNotAdded"), body: errorMessage(e) });
    }
  };

  const launch = async () => {
    if (!project) return;
    setBusy(true);
    try {
      let wt = worktree;
      if (creatingWorktree) {
        const branch = newBranch.trim() || defaultBranch(name);
        try {
          wt = await api.gitWorktreeAdd(project.id, branch, true);
        } catch (e) {
          toast({ kind: "error", title: t("sessions.new.worktreeFailed"), body: errorMessage(e) });
          return;
        }
      }
      const s = await api.sessionCreate({
        provider,
        projectId: project.id,
        worktreePath: wt || undefined,
        cwd: wt || undefined,
        name: name.trim() || undefined,
        initialPrompt: isShell ? undefined : prompt.trim() || undefined,
        includeMemory: provider !== "claude-code" ? false : memory ? includeMemory : undefined,
        shell: isShell ? shellId : undefined,
        launch: provider === "claude-code" && hasLaunchOptions(launchOpts) ? launchOpts : undefined,
      });
      const groupId = templates.find((x) => x.id === templateId)?.groupId;
      upsertSession(groupId ? { ...(await api.sessionSetGroup(s.id, groupId).catch(() => s)), live: true } : s);
      closeNewSession();
      openInWorkspace(s.id);
    } catch (e) {
      toast({ kind: "error", title: t("sessions.new.startFailed"), body: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={newSessionOpen}
      onOpenChange={(o) => !o && closeNewSession()}
      title={t("sessions.new.title")}
      description={provider === "shell" ? t("sessions.new.descShell") : t("sessions.new.descAgent")}
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={closeNewSession}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" loading={busy} disabled={!project || det?.installed === false || (isShell && !shellId)} onClick={launch}>
            <Rocket /> {t("sessions.new.launch", { name: providerMeta[provider].short })}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {templates.length > 0 && (
          <div>
            <Label hint={templateId ? <button className="text-danger hover:underline" onClick={async () => { await api.templateDelete(templateId); setTemplates((list) => list.filter((x) => x.id !== templateId)); setTemplateId(""); }}>{t("sessions.new.deleteTemplate")}</button> : t("sessions.new.optional")}>
              {t("sessions.new.fromTemplate")}
            </Label>
            <Select value={templateId} onChange={(e) => applyTemplate(e.target.value)} aria-label={t("sessions.new.template")}>
              <option value="">{t("sessions.new.noTemplate")}</option>
              {templates.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
            </Select>
          </div>
        )}
        {claudeOnly ? (
          <div className="flex items-center gap-3 rounded-lg border border-accent/40 bg-accent-soft p-3">
            <ProviderMark provider="claude-code" size={28} />
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-medium">Claude Code</div>
              <div className={cn("truncate text-[11px]", det?.installed === false ? "text-danger" : "text-fg-subtle")}>
                {det == null ? t("common.detecting") : det.installed ? `v${det.version}` : t("common.notInstalled")} · {t("sessions.new.claudeMode")}
              </div>
            </div>
          </div>
        ) : (
        <div>
          <Label>{t("sessions.new.agentOrTerminal")}</Label>
          <div className="grid grid-cols-3 gap-2">
            {([...AGENTS, "shell"] as ProviderId[]).map((p) => {
              const dd = p === "shell" ? undefined : detections[p];
              return (
                <button
                  key={p}
                  onClick={() => setProvider(p)}
                  className={cn(
                    "flex items-center gap-3 rounded-lg border p-3 text-left transition-colors",
                    provider === p ? "border-accent bg-accent-soft" : "border-border hover:border-border-strong hover:bg-hover/50",
                  )}
                >
                  <ProviderMark provider={p} size={28} />
                  <div className="min-w-0">
                    <div className="text-[13px] font-medium">{providerMeta[p].label}</div>
                    <div className={cn("truncate text-[11px]", dd?.installed === false ? "text-danger" : "text-fg-subtle")}>
                      {p === "shell" ? t("sessions.new.plainShell") : dd == null ? t("common.detecting") : dd.installed ? `v${dd.version}` : t("common.notInstalled")}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
          {isShell && (
            <div className="mt-2">
              <Select value={shellId} aria-label={t("sessions.new.shell")} onChange={(e) => setShellId(e.target.value)}>
                {shells.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                    {s.default ? ` (${t("common.default")})` : ""}
                  </option>
                ))}
              </Select>
              <p className="mt-1 text-[11px] text-fg-subtle">
                {t("sessions.new.shellNoEvents")}
              </p>
            </div>
          )}
          {det?.installed === false && (
            <div className="mt-2 text-xs text-fg-muted">
              {t("sessions.new.notFound", { name: providerMeta[provider].label })}{" "}
              <button className="text-accent hover:underline" onClick={() => { closeNewSession(); navigate({ name: "provider", id: provider }); }}>
                {t("sessions.new.installConfig")}
              </button>
            </div>
          )}
        </div>
        )}

        <div>
          <Label hint={<button className="text-accent hover:underline" onClick={addFolder}>{t("sessions.new.addFolder")}</button>}>{t("sessions.new.project")}</Label>
          {projects.length === 0 ? (
            <Button variant="outline" className="w-full" onClick={addFolder}>
              <FolderOpen /> {t("sessions.new.chooseFolder")}
            </Button>
          ) : (
            <Select value={projectId} onChange={(e) => { setProjectId(e.target.value); setWorktree(""); }}>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} — {p.path}
                </option>
              ))}
            </Select>
          )}
        </div>

        {(worktrees.length > 0 || isRepo) && (
          <div>
            <Label hint={t("sessions.new.isolate")}>{t("sessions.new.workingTree")}</Label>
            <Select value={worktree} onChange={(e) => { setWorktree(e.target.value); if (e.target.value === NEW_WORKTREE && !newBranch) setNewBranch(defaultBranch(name)); }}>
              <option value="">{t("sessions.new.mainTree")}</option>
              {isRepo && <option value={NEW_WORKTREE}>{t("sessions.new.newWorktreeOption")}</option>}
              {worktrees.map((w) => (
                <option key={w.path} value={w.path}>
                  {w.branch ?? t("sessions.new.detached")} — {w.path}
                </option>
              ))}
            </Select>
            {creatingWorktree && (
              <div className="mt-2">
                <Input value={newBranch} aria-label={t("sessions.new.newBranch")} placeholder={defaultBranch(name)} onChange={(e) => setNewBranch(e.target.value)} />
                <p className="mt-1 text-[11px] text-fg-subtle">
                  {t("sessions.new.worktreeHelp", {
                    base: baseBranch ?? t("sessions.new.currentCommit"),
                    folder: basename(project?.path ?? ""),
                    target: baseBranch ?? t("sessions.new.baseBranch"),
                  })}
                  {provider === "claude-code" && ` ${t("sessions.new.claudeTrust")}`}
                </p>
              </div>
            )}
          </div>
        )}

        {injected.length > 0 && (
          <div className="text-[11px] text-fg-subtle" data-testid="secrets-injected">
            {t("sessions.new.secretsInjected")} <span className="font-mono text-fg-muted">{injected.map((x) => x.name).join(", ")}</span>
          </div>
        )}

        {conflicts.length > 0 && (
          <div className="flex items-start gap-2 rounded-md border border-warning/40 bg-warning/10 p-2.5 text-xs text-fg">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warning" />
            <span>
              {t("sessions.new.conflict", { n: conflicts.length, names: conflicts.map((s) => s.name).join(", ") })}
            </span>
          </div>
        )}

        <div>
          <Label hint={t("sessions.new.optional")}>{t("sessions.new.sessionName")}</Label>
          <Input value={name} maxLength={200} placeholder={t("sessions.new.namePlaceholder")} onChange={(e) => setName(e.target.value)} />
        </div>
        {!isShell && (
          <div>
            <Label hint={t("sessions.new.initialPromptHint")}>{t("sessions.new.initialPrompt")}</Label>
            <Textarea rows={3} value={prompt} maxLength={20000} placeholder={t("sessions.new.promptPlaceholder")} onChange={(e) => setPrompt(e.target.value)} />
          </div>
        )}
        {provider === "claude-code" && <ClaudeLaunchOptions key={templateId} value={launchOpts} onChange={setLaunchOpts} />}
        {memory && provider === "claude-code" && (
          <div className="rounded-md border border-border bg-panel p-2.5 text-xs">
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={includeMemory} onChange={(e) => setIncludeMemory(e.target.checked)} aria-label={t("sessions.new.includeMemoryAria")} />
              <span>
                {t("sessions.new.includeMemory", { n: memory.count, chars: memory.text.length.toLocaleString(dateLocale()) })}
              </span>
              <button className="ml-auto text-accent hover:underline" onClick={() => setShowMemory((v) => !v)}>
                {showMemory ? t("sessions.new.hide") : t("sessions.new.preview")}
              </button>
            </label>
            {showMemory && (
              <pre className="selectable mt-2 max-h-48 overflow-auto whitespace-pre-wrap rounded bg-bg p-2 font-mono text-[11px] text-fg-muted">{memory.text}</pre>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}

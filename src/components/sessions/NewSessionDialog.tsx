import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, FolderOpen, Rocket } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { MemoryPreview, ProviderId, SecretInfo, SessionTemplate, ShellInfo, Worktree } from "../../lib/types";
import { secretsFor } from "../SecretsSettings";
import { AGENTS, basename, cn, providerMeta, samePath } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderMark } from "../badges";
import { Button, Dialog, Input, Label, Select, Textarea } from "../ui";

const NEW_WORKTREE = "__new_worktree__";

/** Default branch for a new session worktree: `dcp/<session name>` or `dcp/session-<date>`. */
export function defaultBranch(name: string, now = new Date()): string {
  const slug = name.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40);
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}`;
  return `dcp/${slug || `session-${stamp}`}`;
}

export function NewSessionDialog() {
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

  useEffect(() => {
    if (!newSessionOpen) return;
    const installed = (p: ProviderId) => detections[p]?.installed;
    setProvider(d.provider ?? AGENTS.find((p) => installed(p)) ?? "claude-code");
    setProjectId(d.projectId ?? projects[0]?.id ?? "");
    setWorktree(d.worktreePath ?? "");
    setName(d.name ?? "");
    setPrompt(d.initialPrompt ?? "");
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
    () => Object.values(sessions).filter((s) => s.live && cwd && samePath(s.cwd, cwd)),
    [sessions, cwd],
  );
  const isShell = provider === "shell";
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
    const t = templates.find((x) => x.id === id);
    if (!t) return;
    setProvider(t.provider);
    if (t.projectId && projects.some((p) => p.id === t.projectId)) setProjectId(t.projectId);
    setName(t.sessionName ?? "");
    setPrompt(t.initialPrompt ?? "");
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
    const dir = await openDialog({ directory: true, multiple: false, title: "Choose a project folder" });
    if (typeof dir !== "string") return;
    try {
      const p = await api.projectAdd(dir);
      upsertProject(p);
      setProjectId(p.id);
    } catch (e) {
      toast({ kind: "error", title: "Cannot add project", body: errorMessage(e) });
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
          toast({ kind: "error", title: "Worktree not created", body: errorMessage(e) });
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
      });
      const groupId = templates.find((x) => x.id === templateId)?.groupId;
      upsertSession(groupId ? { ...(await api.sessionSetGroup(s.id, groupId).catch(() => s)), live: true } : s);
      closeNewSession();
      openInWorkspace(s.id);
    } catch (e) {
      toast({ kind: "error", title: "Session could not start", body: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={newSessionOpen}
      onOpenChange={(o) => !o && closeNewSession()}
      title="New coding session"
      description={provider === "shell" ? "Opens a shell in an integrated terminal." : "Launches the real agent CLI in an integrated terminal."}
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={closeNewSession}>
            Cancel
          </Button>
          <Button variant="primary" loading={busy} disabled={!project || det?.installed === false || (isShell && !shellId)} onClick={launch}>
            <Rocket /> Launch {providerMeta[provider].short}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {templates.length > 0 && (
          <div>
            <Label hint={templateId ? <button className="text-danger hover:underline" onClick={async () => { await api.templateDelete(templateId); setTemplates((t) => t.filter((x) => x.id !== templateId)); setTemplateId(""); }}>Delete template</button> : "optional"}>
              Start from a template
            </Label>
            <Select value={templateId} onChange={(e) => applyTemplate(e.target.value)} aria-label="Template">
              <option value="">No template</option>
              {templates.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
            </Select>
          </div>
        )}
        <div>
          <Label>Agent or terminal</Label>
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
                      {p === "shell" ? "Plain shell" : dd == null ? "Detecting…" : dd.installed ? `v${dd.version}` : "Not installed"}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
          {isShell && (
            <div className="mt-2">
              <Select value={shellId} aria-label="Shell" onChange={(e) => setShellId(e.target.value)}>
                {shells.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                    {s.default ? " (default)" : ""}
                  </option>
                ))}
              </Select>
              <p className="mt-1 text-[11px] text-fg-subtle">
                A terminal has no agent events: DevCorePilot only shows whether it is running and how it ended.
              </p>
            </div>
          )}
          {det?.installed === false && (
            <div className="mt-2 text-xs text-fg-muted">
              {providerMeta[provider].label} was not found.{" "}
              <button className="text-accent hover:underline" onClick={() => { closeNewSession(); navigate({ name: "provider", id: provider }); }}>
                Installation & configuration
              </button>
            </div>
          )}
        </div>

        <div>
          <Label hint={<button className="text-accent hover:underline" onClick={addFolder}>Add folder…</button>}>Project</Label>
          {projects.length === 0 ? (
            <Button variant="outline" className="w-full" onClick={addFolder}>
              <FolderOpen /> Choose a project folder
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
            <Label hint="isolate parallel work">Working tree</Label>
            <Select value={worktree} onChange={(e) => { setWorktree(e.target.value); if (e.target.value === NEW_WORKTREE && !newBranch) setNewBranch(defaultBranch(name)); }}>
              <option value="">Main working tree</option>
              {isRepo && <option value={NEW_WORKTREE}>New worktree on its own branch…</option>}
              {worktrees.map((w) => (
                <option key={w.path} value={w.path}>
                  {w.branch ?? "detached"} — {w.path}
                </option>
              ))}
            </Select>
            {creatingWorktree && (
              <div className="mt-2">
                <Input value={newBranch} aria-label="New branch" placeholder={defaultBranch(name)} onChange={(e) => setNewBranch(e.target.value)} />
                <p className="mt-1 text-[11px] text-fg-subtle">
                  A new branch from {baseBranch ?? "the current commit"}, in a folder next to the project ({basename(project?.path ?? "")}.worktrees). When the session
                  ends you can review its changes, commit and merge them into {baseBranch ?? "the base branch"} — only when you confirm.
                  {provider === "claude-code" && " Claude Code asks whether you trust this new folder: answer it in the terminal."}
                </p>
              </div>
            )}
          </div>
        )}

        {injected.length > 0 && (
          <div className="text-[11px] text-fg-subtle" data-testid="secrets-injected">
            Secrets from the keychain set as environment variables: <span className="font-mono text-fg-muted">{injected.map((x) => x.name).join(", ")}</span>
          </div>
        )}

        {conflicts.length > 0 && (
          <div className="flex items-start gap-2 rounded-md border border-warning/40 bg-warning/10 p-2.5 text-xs text-fg">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warning" />
            <span>
              {conflicts.length} running session{conflicts.length > 1 ? "s" : ""} already work{conflicts.length > 1 ? "" : "s"} in this
              folder. Agents editing the same files can conflict — consider a separate Git worktree.
            </span>
          </div>
        )}

        <div>
          <Label hint="optional">Session name</Label>
          <Input value={name} maxLength={200} placeholder="e.g. Refactor auth middleware" onChange={(e) => setName(e.target.value)} />
        </div>
        {!isShell && (
          <div>
            <Label hint="optional — sent as the agent's first prompt">Initial prompt</Label>
            <Textarea rows={3} value={prompt} maxLength={20000} placeholder="What should the agent work on?" onChange={(e) => setPrompt(e.target.value)} />
          </div>
        )}
        {memory && provider === "claude-code" && (
          <div className="rounded-md border border-border bg-panel p-2.5 text-xs">
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={includeMemory} onChange={(e) => setIncludeMemory(e.target.checked)} aria-label="Include memory" />
              <span>
                Include memory from previous sessions ({memory.count} note{memory.count > 1 ? "s" : ""}, {memory.text.length.toLocaleString()} characters)
              </span>
              <button className="ml-auto text-accent hover:underline" onClick={() => setShowMemory((v) => !v)}>
                {showMemory ? "Hide" : "Preview"}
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

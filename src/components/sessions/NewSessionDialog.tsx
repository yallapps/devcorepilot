import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { AlertTriangle, FolderOpen, Rocket } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { MemoryPreview, ProviderId, SessionTemplate, Worktree } from "../../lib/types";
import { cn, providerMeta, samePath } from "../../lib/utils";
import { useApp } from "../../stores/app";
import { ProviderMark } from "../badges";
import { Button, Dialog, Input, Label, Select, Textarea } from "../ui";

export function NewSessionDialog() {
  const { newSessionOpen, newSessionDefaults: d, closeNewSession, projects, detections, sessions, upsertSession, upsertProject, openInWorkspace, toast, navigate } = useApp();
  const [provider, setProvider] = useState<ProviderId>("claude-code");
  const [projectId, setProjectId] = useState<string>("");
  const [worktree, setWorktree] = useState<string>("");
  const [worktrees, setWorktrees] = useState<Worktree[]>([]);
  const [name, setName] = useState("");
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!newSessionOpen) return;
    const installed = (p: ProviderId) => detections[p]?.installed;
    setProvider(d.provider ?? (installed("claude-code") || !installed("codex") ? "claude-code" : "codex"));
    setProjectId(d.projectId ?? projects[0]?.id ?? "");
    setWorktree(d.worktreePath ?? "");
    setName(d.name ?? "");
    setPrompt(d.initialPrompt ?? "");
  }, [newSessionOpen]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setWorktrees([]);
    if (!projectId || !newSessionOpen) return;
    api.gitOverview(projectId).then((o) => setWorktrees(o.worktrees.filter((w) => !w.isMain)), () => {});
  }, [projectId, newSessionOpen]);

  const project = projects.find((p) => p.id === projectId);
  const cwd = worktree || project?.path || "";
  const conflicts = useMemo(
    () => Object.values(sessions).filter((s) => s.live && cwd && samePath(s.cwd, cwd)),
    [sessions, cwd],
  );
  const det = detections[provider];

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

  // AI memory offered to this session (only when enabled with consent; Claude Code only).
  const [memory, setMemory] = useState<MemoryPreview | null>(null);
  const [includeMemory, setIncludeMemory] = useState(true);
  const [showMemory, setShowMemory] = useState(false);
  useEffect(() => {
    setMemory(null);
    setIncludeMemory(true);
    if (!newSessionOpen || !cwd || provider !== "claude-code") return;
    api.aiMemoryPreview(cwd, projectId || undefined).then(setMemory, () => {});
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
      const s = await api.sessionCreate({
        provider,
        projectId: project.id,
        worktreePath: worktree || undefined,
        cwd: worktree || undefined,
        name: name.trim() || undefined,
        initialPrompt: prompt.trim() || undefined,
        includeMemory: memory ? includeMemory : undefined,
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
      description="Launches the real agent CLI in an integrated terminal."
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={closeNewSession}>
            Cancel
          </Button>
          <Button variant="primary" loading={busy} disabled={!project || det?.installed === false} onClick={launch}>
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
          <Label>Agent</Label>
          <div className="grid grid-cols-2 gap-2">
            {(["claude-code", "codex"] as ProviderId[]).map((p) => {
              const dd = detections[p];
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
                      {dd == null ? "Detecting…" : dd.installed ? `v${dd.version}` : "Not installed"}
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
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

        {worktrees.length > 0 && (
          <div>
            <Label hint="isolate parallel work">Working tree</Label>
            <Select value={worktree} onChange={(e) => setWorktree(e.target.value)}>
              <option value="">Main working tree</option>
              {worktrees.map((w) => (
                <option key={w.path} value={w.path}>
                  {w.branch ?? "detached"} — {w.path}
                </option>
              ))}
            </Select>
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
        <div>
          <Label hint="optional — sent as the agent's first prompt">Initial prompt</Label>
          <Textarea rows={3} value={prompt} maxLength={20000} placeholder="What should the agent work on?" onChange={(e) => setPrompt(e.target.value)} />
        </div>
        {memory && (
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

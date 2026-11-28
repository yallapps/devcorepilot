import { copyText } from "../lib/clipboard";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { ArrowLeft, Download, FileDiff, FolderOpen, GitBranch, GitCommit, Plus, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { DiffDialog } from "../components/git/DiffDialog";
import { Button, Card, ConfirmDialog, Dialog, EmptyState, IconButton, Input, Label, Select, Spinner, Textarea } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import type { Commit, GitOverview, MemoryEntry, MemoryKind, Project } from "../lib/types";
import { cn, relativeTime } from "../lib/utils";
import { useApp } from "../stores/app";
import { SessionList } from "./Sessions";

type Tab = "sessions" | "git" | "worktrees" | "memory" | "settings";

function GitTab({ project }: { project: Project }) {
  const toast = useApp((s) => s.toast);
  const [git, setGit] = useState<GitOverview | null>(null);
  const [log, setLog] = useState<Commit[]>([]);
  const [diff, setDiff] = useState<string | null | undefined>(undefined);
  const [target, setTarget] = useState<string | null>(null);
  const load = useCallback(() => {
    api.gitOverview(project.id).then(setGit, (e) => toast({ kind: "error", title: "Git error", body: errorMessage(e) }));
    api.gitLog(project.id, 30).then(setLog, () => setLog([]));
  }, [project.id, toast]);
  useEffect(load, [load]);
  if (!git) return <div className="flex justify-center py-10"><Spinner /></div>;
  if (!git.isRepo) return <EmptyState icon={<GitBranch />} title="Not a Git repository" body="Initialize Git in this folder to see status, history and worktrees." />;
  const st = git.status!;
  const current = st.branch;
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <section>
        <div className="mb-2 flex items-center gap-2">
          <GitBranch className="size-4 text-fg-subtle" />
          <Select className="h-7 w-56" value={current ?? ""} onChange={(e) => setTarget(e.target.value)} aria-label="Switch branch">
            {!current && <option value="">(detached HEAD)</option>}
            {git.branches.map((b) => <option key={b.name} value={b.name}>{b.name}</option>)}
          </Select>
          {st.upstream && <span className="text-[11px] text-fg-subtle">↑{st.ahead} ↓{st.behind} {st.upstream}</span>}
          <div className="ml-auto flex gap-1">
            <Button size="sm" variant="ghost" onClick={() => setDiff(null)} disabled={st.clean}><FileDiff /> Full diff</Button>
            <IconButton label="Refresh" onClick={load}><RefreshCw /></IconButton>
          </div>
        </div>
        <Card className="overflow-hidden">
          {st.files.length === 0 ? (
            <EmptyState title="Working tree clean" />
          ) : (
            st.files.map((f) => (
              <button key={f.path} onClick={() => f.kind !== "untracked" && setDiff(f.path)} className="flex w-full items-center gap-3 border-b border-border px-3 py-1.5 text-left text-xs last:border-b-0 hover:bg-hover/50">
                <span className="w-20 shrink-0 text-fg-subtle">{f.kind}</span>
                <span className="truncate">{f.path}</span>
                {f.staged !== "." && f.kind !== "untracked" && <span className="ml-auto shrink-0 text-[10px] text-success">staged</span>}
              </button>
            ))
          )}
        </Card>
      </section>
      <section>
        <div className="mb-2 flex items-center gap-2 text-xs font-medium"><GitCommit className="size-4 text-fg-subtle" /> Recent commits</div>
        <Card className="overflow-hidden">
          {log.length === 0 ? <EmptyState title="No commits yet" /> : log.map((c) => (
            <div key={c.hash} className="flex items-center gap-3 border-b border-border px-3 py-1.5 text-xs last:border-b-0">
              <code className="shrink-0 text-accent">{c.short}</code>
              <span className="selectable truncate">{c.subject}</span>
              <span className="ml-auto shrink-0 text-fg-subtle">{c.author} · {relativeTime(c.date)}</span>
            </div>
          ))}
        </Card>
      </section>
      {diff !== undefined && <DiffDialog projectId={project.id} file={diff ?? undefined} onClose={() => setDiff(undefined)} />}
      <ConfirmDialog
        open={target !== null}
        onOpenChange={(o) => !o && setTarget(null)}
        title={`Switch to “${target}”?`}
        confirmLabel="Switch branch"
        body="DevCorePilot only switches branches when there are no uncommitted changes to tracked files. Running agents in this folder will see the new branch."
        onConfirm={async () => {
          try {
            await api.gitCheckout(project.id, target!);
            toast({ kind: "success", title: `Switched to ${target}` });
            load();
          } catch (e) {
            toast({ kind: "error", title: "Branch not switched", body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}

function WorktreesTab({ project }: { project: Project }) {
  const { toast, openNewSession, sessions } = useApp();
  const [git, setGit] = useState<GitOverview | null>(null);
  const [creating, setCreating] = useState(false);
  const [branch, setBranch] = useState("");
  const [isNew, setIsNew] = useState(true);
  const [removeTarget, setRemoveTarget] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => api.gitOverview(project.id).then(setGit, () => setGit(null)), [project.id]);
  useEffect(() => void load(), [load]);
  if (!git) return <div className="flex justify-center py-10"><Spinner /></div>;
  if (!git.isRepo) return <EmptyState title="Not a Git repository" />;
  return (
    <div>
      <div className="mb-3 flex items-center justify-between">
        <div className="text-xs text-fg-muted">Worktrees let several agents work on separate branches without touching each other's files.</div>
        <Button size="sm" variant="primary" onClick={() => { setBranch(""); setCreating(true); }}><Plus /> New worktree</Button>
      </div>
      <Card className="overflow-hidden">
        {git.worktrees.map((w) => {
          const users = Object.values(sessions).filter((s) => s.live && s.cwd.replace(/\\/g, "/").toLowerCase() === w.path.replace(/\\/g, "/").toLowerCase());
          return (
            <div key={w.path} className="flex items-center gap-3 border-b border-border px-4 py-2.5 last:border-b-0">
              <GitBranch className="size-4 text-fg-subtle" />
              <div className="min-w-0 flex-1">
                <div className="text-[13px] font-medium">{w.branch ?? "detached"} {w.isMain && <span className="ml-1 text-[10px] uppercase text-fg-subtle">main</span>}</div>
                <div className="truncate text-[11px] text-fg-subtle">{w.path}</div>
              </div>
              {users.length > 0 && <span className="text-[11px] text-success">{users.length} running</span>}
              {!w.isMain && (
                <>
                  <Button size="sm" onClick={() => openNewSession({ projectId: project.id, worktreePath: w.path })}><Plus /> Session</Button>
                  <IconButton label="Remove worktree" onClick={() => setRemoveTarget(w.path)}><Trash2 /></IconButton>
                </>
              )}
            </div>
          );
        })}
      </Card>
      <Dialog
        open={creating}
        onOpenChange={setCreating}
        title="New worktree"
        description={`Created next to the repository in ${project.name}.worktrees/`}
        width="max-w-md"
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreating(false)}>Cancel</Button>
            <Button
              variant="primary"
              loading={busy}
              disabled={!branch.trim()}
              onClick={async () => {
                setBusy(true);
                try {
                  const path = await api.gitWorktreeAdd(project.id, branch.trim(), isNew);
                  toast({ kind: "success", title: "Worktree created", body: path });
                  setCreating(false);
                  void load();
                } catch (e) {
                  toast({ kind: "error", title: "Worktree not created", body: errorMessage(e) });
                } finally {
                  setBusy(false);
                }
              }}
            >
              Create
            </Button>
          </>
        }
      >
        <div className="space-y-3">
          <div>
            <Label>Branch</Label>
            {isNew ? (
              <Input autoFocus value={branch} placeholder="feature/my-task" onChange={(e) => setBranch(e.target.value)} />
            ) : (
              <Select value={branch} onChange={(e) => setBranch(e.target.value)}>
                <option value="">Choose a branch</option>
                {git.branches.filter((b) => !git.worktrees.some((w) => w.branch === b.name)).map((b) => <option key={b.name}>{b.name}</option>)}
              </Select>
            )}
          </div>
          <label className="flex items-center gap-2 text-xs text-fg-muted">
            <input type="checkbox" checked={isNew} onChange={(e) => { setIsNew(e.target.checked); setBranch(""); }} /> Create a new branch from the current HEAD
          </label>
        </div>
      </Dialog>
      <ConfirmDialog
        open={removeTarget !== null}
        onOpenChange={(o) => !o && setRemoveTarget(null)}
        title="Remove this worktree?"
        danger
        confirmLabel="Remove worktree"
        body="Git refuses to remove a worktree that has uncommitted changes — DevCorePilot never forces it. The branch itself is kept."
        onConfirm={async () => {
          try {
            await api.gitWorktreeRemove(project.id, removeTarget!);
            void load();
          } catch (e) {
            toast({ kind: "error", title: "Worktree not removed", body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}

const kinds: { id: MemoryKind; label: string }[] = [
  { id: "architecture", label: "Architecture" },
  { id: "convention", label: "Convention" },
  { id: "decision", label: "Decision" },
  { id: "dependency", label: "Dependency" },
  { id: "issue", label: "Known issue" },
  { id: "instruction", label: "Instruction" },
];

function MemoryTab({ project }: { project: Project }) {
  const toast = useApp((s) => s.toast);
  const [items, setItems] = useState<MemoryEntry[]>([]);
  const [edit, setEdit] = useState<Partial<MemoryEntry> | null>(null);
  const [del, setDel] = useState<MemoryEntry | null>(null);
  const load = useCallback(() => api.memoryList(project.id).then(setItems, () => {}), [project.id]);
  useEffect(() => void load(), [load]);
  const exportMd = async () => {
    const path = await saveDialog({ defaultPath: `${project.name}-memory.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (!path) return;
    try {
      await api.memoryExportFile(project.id, path);
      toast({ kind: "success", title: "Project memory exported", body: path });
    } catch (e) {
      toast({ kind: "error", title: "Export failed", body: errorMessage(e) });
    }
  };
  return (
    <div>
      <div className="mb-3 flex items-center justify-between gap-3">
        <div className="text-xs text-fg-muted">Stored locally in DevCorePilot's database. Never sent anywhere unless you include it in a prompt or handoff.</div>
        <div className="flex gap-2">
          <Button size="sm" variant="ghost" onClick={async () => { await copyText(await api.memoryExport(project.id)); toast({ kind: "success", title: "Copied as Markdown" }); }} disabled={!items.length}>Copy</Button>
          <Button size="sm" variant="ghost" onClick={exportMd} disabled={!items.length}><Download /> Export…</Button>
          <Button size="sm" variant="primary" onClick={() => setEdit({ kind: "decision", title: "", body: "" })}><Plus /> Add entry</Button>
        </div>
      </div>
      {items.length === 0 ? (
        <Card><EmptyState title="No project memory yet" body="Record architecture notes, conventions, decisions and known issues for this project." /></Card>
      ) : (
        <div className="grid gap-3 md:grid-cols-2">
          {items.map((m) => (
            <Card key={m.id} className="p-3">
              <div className="flex items-start justify-between gap-2">
                <div>
                  <div className="text-[10px] font-semibold uppercase tracking-wider text-accent">{kinds.find((k) => k.id === m.kind)?.label}</div>
                  <div className="text-[13px] font-medium">{m.title}</div>
                </div>
                <div className="flex">
                  <Button size="sm" variant="ghost" onClick={() => setEdit(m)}>Edit</Button>
                  <IconButton label="Delete" onClick={() => setDel(m)}><Trash2 /></IconButton>
                </div>
              </div>
              <div className="selectable mt-1 line-clamp-5 whitespace-pre-wrap text-xs text-fg-muted">{m.body}</div>
            </Card>
          ))}
        </div>
      )}
      {edit && (
        <Dialog
          open
          onOpenChange={(o) => !o && setEdit(null)}
          title={edit.id ? "Edit memory entry" : "New memory entry"}
          footer={
            <>
              <Button variant="ghost" onClick={() => setEdit(null)}>Cancel</Button>
              <Button
                variant="primary"
                disabled={!edit.title?.trim()}
                onClick={async () => {
                  try {
                    await api.memorySave({ id: edit.id, projectId: project.id, kind: edit.kind as MemoryKind, title: edit.title!, body: edit.body ?? "" });
                    setEdit(null);
                    void load();
                  } catch (e) {
                    toast({ kind: "error", title: "Not saved", body: errorMessage(e) });
                  }
                }}
              >
                Save
              </Button>
            </>
          }
        >
          <div className="space-y-3">
            <div>
              <Label>Type</Label>
              <Select value={edit.kind} onChange={(e) => setEdit({ ...edit, kind: e.target.value as MemoryKind })}>
                {kinds.map((k) => <option key={k.id} value={k.id}>{k.label}</option>)}
              </Select>
            </div>
            <div><Label>Title</Label><Input value={edit.title ?? ""} maxLength={200} onChange={(e) => setEdit({ ...edit, title: e.target.value })} /></div>
            <div><Label>Details</Label><Textarea rows={8} value={edit.body ?? ""} onChange={(e) => setEdit({ ...edit, body: e.target.value })} /></div>
          </div>
        </Dialog>
      )}
      <ConfirmDialog open={!!del} onOpenChange={(o) => !o && setDel(null)} title="Delete memory entry?" danger confirmLabel="Delete" body={`“${del?.title}” will be permanently removed.`} onConfirm={async () => { await api.memoryDelete(del!.id); void load(); }} />
    </div>
  );
}

function SettingsTab({ project }: { project: Project }) {
  const { upsertProject, removeProject, navigate, toast } = useApp();
  const [name, setName] = useState(project.name);
  const [instr, setInstr] = useState(project.instructions);
  const [confirm, setConfirm] = useState(false);
  const dirty = name !== project.name || instr !== project.instructions;
  return (
    <div className="max-w-2xl space-y-4">
      <div><Label>Name</Label><Input value={name} maxLength={200} onChange={(e) => setName(e.target.value)} /></div>
      <div>
        <Label hint="used in handoff packages; never sent automatically">Project instructions</Label>
        <Textarea rows={8} value={instr} placeholder="Conventions, commands, constraints the agents should follow…" onChange={(e) => setInstr(e.target.value)} />
      </div>
      <div className="flex gap-2">
        <Button
          variant="primary"
          disabled={!dirty || !name.trim()}
          onClick={async () => {
            try {
              upsertProject(await api.projectUpdate(project.id, { name: name.trim(), instructions: instr }));
              toast({ kind: "success", title: "Project saved" });
            } catch (e) {
              toast({ kind: "error", title: "Not saved", body: errorMessage(e) });
            }
          }}
        >
          Save changes
        </Button>
      </div>
      <Card className="mt-8 border-danger/30 p-4">
        <div className="text-[13px] font-medium">Remove project</div>
        <div className="mt-1 text-xs text-fg-muted">Removes the project from DevCorePilot. Files on disk are not touched; session history is kept.</div>
        <Button className="mt-3" size="sm" variant="danger" onClick={() => setConfirm(true)}>Remove project…</Button>
      </Card>
      <ConfirmDialog
        open={confirm}
        onOpenChange={setConfirm}
        danger
        title={`Remove “${project.name}”?`}
        confirmLabel="Remove"
        body="Only the DevCorePilot record is removed. Your folder and its files stay untouched."
        onConfirm={async () => {
          try {
            await api.projectRemove(project.id);
            removeProject(project.id);
            navigate({ name: "projects" });
          } catch (e) {
            toast({ kind: "error", title: "Cannot remove project", body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}

export function ProjectDetail({ id }: { id: string }) {
  const { projects, navigate, openNewSession } = useApp();
  const project = projects.find((p) => p.id === id);
  const [tab, setTab] = useState<Tab>("sessions");
  if (!project) return <EmptyState title="Project not found" action={<Button onClick={() => navigate({ name: "projects" })}>Back to projects</Button>} />;
  const tabs: { id: Tab; label: string }[] = [
    { id: "sessions", label: "Sessions" },
    { id: "git", label: "Git" },
    { id: "worktrees", label: "Worktrees" },
    { id: "memory", label: "Memory" },
    { id: "settings", label: "Settings" },
  ];
  return (
    <div className="flex h-full flex-col">
      <div className="border-b border-border px-8 pt-5">
        <button className="mb-2 flex items-center gap-1 text-xs text-fg-subtle hover:text-fg" onClick={() => navigate({ name: "projects" })}>
          <ArrowLeft className="size-3" /> Projects
        </button>
        <div className="flex items-end justify-between gap-4">
          <div className="min-w-0">
            <h1 className="text-xl font-semibold tracking-tight">{project.name}</h1>
            <div className="selectable mt-0.5 truncate text-xs text-fg-subtle">{project.path}</div>
          </div>
          <div className="flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => void revealItemInDir(project.path).catch(() => {})}><FolderOpen /> Reveal</Button>
            <Button size="sm" variant="primary" onClick={() => openNewSession({ projectId: project.id })}><Plus /> New session</Button>
          </div>
        </div>
        <div className="mt-4 flex gap-4">
          {tabs.map((t) => (
            <button key={t.id} onClick={() => setTab(t.id)} className={cn("-mb-px border-b-2 pb-2 text-[13px] transition-colors", tab === t.id ? "border-accent text-fg" : "border-transparent text-fg-muted hover:text-fg")}>
              {t.label}
            </button>
          ))}
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {tab === "sessions" ? (
          <SessionList projectId={project.id} title="Project sessions" />
        ) : (
          <div className="px-8 py-6">
            {tab === "git" && <GitTab project={project} />}
            {tab === "worktrees" && <WorktreesTab project={project} />}
            {tab === "memory" && <MemoryTab project={project} />}
            {tab === "settings" && <SettingsTab project={project} />}
          </div>
        )}
      </div>
    </div>
  );
}

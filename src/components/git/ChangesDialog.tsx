import { GitCommitHorizontal, RefreshCw, Undo2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { FileChange, GitStatus } from "../../lib/types";
import { useApp } from "../../stores/app";
import { Button, ConfirmDialog, Dialog, IconButton, Spinner, Textarea } from "../ui";
import { DiffView } from "./DiffDialog";

const kindColor = (k: FileChange["kind"]) =>
  k === "untracked" || k === "added" ? "var(--success)" : k === "deleted" || k === "conflicted" ? "var(--danger)" : "var(--warning)";

export const isStaged = (f: FileChange) => f.staged !== "." && f.kind !== "untracked";
export const hasUnstaged = (f: FileChange) => f.unstaged !== "." || f.kind === "untracked";

/**
 * Review of a working tree (A.6, TD-024): per-file diff, stage / unstage, commit of what is staged
 * after a confirmation that shows exactly what will be committed. Discarding a file's changes is
 * confirmed too and refused for untracked files. Nothing happens without a click.
 */
export function ChangesDialog({
  projectId,
  worktree,
  onClose,
  onCommitted,
}: {
  projectId: string;
  worktree?: string;
  onClose: () => void;
  onCommitted?: () => void;
}) {
  const { toast } = useApp();
  const [status, setStatus] = useState<GitStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [diff, setDiff] = useState<{ staged: string; unstaged: string } | null>(null);
  const [message, setMessage] = useState("");
  const [confirmCommit, setConfirmCommit] = useState(false);
  const [discardTarget, setDiscardTarget] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const o = await api.gitOverview(projectId, worktree);
      if (!o.isRepo || !o.status) throw new Error("Not a Git repository.");
      setStatus(o.status);
      setError(null);
      setSelected((cur) => (cur && o.status!.files.some((f) => f.path === cur) ? cur : o.status!.files[0]?.path ?? null));
    } catch (e) {
      setError(errorMessage(e));
    }
  }, [projectId, worktree]);
  useEffect(() => void load(), [load]);

  const file = status?.files.find((f) => f.path === selected) ?? null;
  useEffect(() => {
    setDiff(null);
    if (!file) return;
    Promise.all([
      isStaged(file) ? api.gitDiff(projectId, file.path, true, worktree) : Promise.resolve(""),
      hasUnstaged(file) ? api.gitDiff(projectId, file.path, false, worktree) : Promise.resolve(""),
    ]).then(([staged, unstaged]) => setDiff({ staged, unstaged }), (e) => setError(errorMessage(e)));
  }, [projectId, worktree, file?.path, file?.staged, file?.unstaged]); // eslint-disable-line react-hooks/exhaustive-deps

  const run = async (title: string, fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast({ kind: "error", title, body: errorMessage(e) });
    } finally {
      setBusy(false);
      await load();
    }
  };

  const files = status?.files ?? [];
  const staged = files.filter(isStaged);
  const toggle = (f: FileChange) =>
    run(isStaged(f) ? "Cannot unstage" : "Cannot stage", () => api.gitStage(projectId, [f.path], !isStaged(f), worktree));
  const stageAll = (on: boolean) => {
    const paths = files.filter((f) => (on ? hasUnstaged(f) : isStaged(f))).map((f) => f.path);
    if (paths.length) void run(on ? "Cannot stage" : "Cannot unstage", () => api.gitStage(projectId, paths, on, worktree));
  };
  const conflicted = files.some((f) => f.kind === "conflicted");
  const canCommit = staged.length > 0 && message.trim().length > 0 && !conflicted && !busy;

  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title="Changes"
      description={`${worktree ?? "Main folder"} · branch ${status?.branch ?? "…"}`}
      width="max-w-6xl"
    >
      {error && <div className="mb-2 text-xs text-danger">{error}</div>}
      {!status && !error ? (
        <div className="flex justify-center py-10"><Spinner /></div>
      ) : (
        <div className="grid h-[62vh] grid-cols-[280px_minmax(0,1fr)] gap-3">
          <div className="flex min-h-0 flex-col rounded-md border border-border">
            <div className="flex h-8 items-center gap-2 border-b border-border px-2 text-[11px] text-fg-subtle">
              <span>{files.length} changed · {staged.length} staged</span>
              <div className="ml-auto flex">
                <Button size="sm" variant="ghost" disabled={busy || !files.some(hasUnstaged)} onClick={() => stageAll(true)}>Stage all</Button>
                <IconButton label="Refresh" onClick={() => void load()}><RefreshCw /></IconButton>
              </div>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto p-1" role="list" aria-label="Changed files">
              {files.length === 0 && <div className="py-6 text-center text-xs text-fg-subtle">No changes.</div>}
              {files.map((f) => (
                <div
                  key={f.path}
                  role="listitem"
                  className={`group flex items-center gap-2 rounded px-1.5 py-1 text-xs ${selected === f.path ? "bg-accent/10" : "hover:bg-hover"}`}
                >
                  <input
                    type="checkbox"
                    aria-label={`Stage ${f.path}`}
                    checked={isStaged(f) && !hasUnstaged(f) ? true : false}
                    ref={(el) => {
                      if (el) el.indeterminate = isStaged(f) && hasUnstaged(f);
                    }}
                    disabled={busy || f.kind === "conflicted"}
                    onChange={() => void (isStaged(f) && hasUnstaged(f) ? run("Cannot stage", () => api.gitStage(projectId, [f.path], true, worktree)) : toggle(f))}
                  />
                  <button className="flex min-w-0 flex-1 items-center gap-1.5 text-left" title={f.path} onClick={() => setSelected(f.path)}>
                    <span className="w-3 font-mono text-[10px]" style={{ color: kindColor(f.kind) }}>
                      {f.kind === "untracked" ? "U" : f.kind[0].toUpperCase()}
                    </span>
                    <span className="truncate text-fg-muted">{f.path}</span>
                  </button>
                  {f.kind !== "untracked" && f.unstaged !== "." && f.kind !== "conflicted" && (
                    <IconButton label={`Discard changes to ${f.path}`} className="opacity-0 group-hover:opacity-100" onClick={() => setDiscardTarget(f.path)}>
                      <Undo2 />
                    </IconButton>
                  )}
                </div>
              ))}
            </div>
            <div className="border-t border-border p-2">
              {conflicted && <div className="mb-1.5 text-[11px] text-danger">Resolve the conflicted files before committing.</div>}
              <Textarea
                rows={3}
                value={message}
                placeholder="Commit message"
                aria-label="Commit message"
                className="text-xs"
                onChange={(e) => setMessage(e.target.value)}
              />
              <Button className="mt-1.5 w-full" size="sm" variant="primary" disabled={!canCommit} onClick={() => setConfirmCommit(true)}>
                <GitCommitHorizontal /> Commit {staged.length} file{staged.length === 1 ? "" : "s"}…
              </Button>
            </div>
          </div>
          <div className="min-h-0 overflow-y-auto">
            {!file ? (
              <div className="py-10 text-center text-xs text-fg-subtle">Select a file to review its changes.</div>
            ) : diff === null ? (
              <div className="flex justify-center py-10"><Spinner /></div>
            ) : (
              <div className="space-y-3">
                {diff.staged.trim() && (
                  <div>
                    <div className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-fg-subtle">Staged</div>
                    <DiffView diff={diff.staged} />
                  </div>
                )}
                {(diff.unstaged.trim() || !diff.staged.trim()) && (
                  <div>
                    {diff.staged.trim() && <div className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-fg-subtle">Not staged</div>}
                    <DiffView diff={diff.unstaged} />
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
      <ConfirmDialog
        open={confirmCommit}
        onOpenChange={setConfirmCommit}
        title={`Commit on ${status?.branch ?? "a detached HEAD"}?`}
        confirmLabel="Commit"
        body={
          <div className="space-y-2 text-xs">
            <p>Only the staged files are committed. The repository's own hooks run as usual. Nothing is pushed.</p>
            <pre className="selectable max-h-24 overflow-auto whitespace-pre-wrap rounded border border-border bg-bg-subtle p-2">{message.trim()}</pre>
            <ul className="max-h-32 overflow-auto font-mono text-[11px] text-fg-muted">
              {staged.map((f) => <li key={f.path}>{f.path}</li>)}
            </ul>
          </div>
        }
        onConfirm={() =>
          run("Commit failed", async () => {
            const hash = await api.gitCommit(projectId, message, worktree);
            setMessage("");
            toast({ kind: "success", title: "Committed", body: hash.slice(0, 12) });
            onCommitted?.();
          })
        }
      />
      <ConfirmDialog
        open={discardTarget !== null}
        onOpenChange={(o) => !o && setDiscardTarget(null)}
        title="Discard these changes?"
        danger
        confirmLabel="Discard"
        body={<>The unstaged changes to <b className="font-mono">{discardTarget}</b> will be lost. Staged changes are kept.</>}
        onConfirm={() => run("Cannot discard", () => api.gitDiscard(projectId, discardTarget!, worktree))}
      />
    </Dialog>
  );
}

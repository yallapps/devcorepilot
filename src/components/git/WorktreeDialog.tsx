import { AlertTriangle, CheckCircle2, FileDiff, GitMerge, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { MergeInfo, MergeOutcome } from "../../lib/types";
import { useT } from "../../i18n";
import { useApp } from "../../stores/app";
import { Button, ConfirmDialog, Dialog, Spinner } from "../ui";
import { ChangesDialog } from "./ChangesDialog";

/**
 * A session's worktree: what its branch would bring to the base, the proposed merge (confirmed,
 * `--no-ff`, aborted on conflict) and the removal of the worktree. Every action is a click
 * followed by a confirmation (A.6, TD-024).
 */
export function WorktreeDialog({
  projectId,
  worktree,
  sessionLive,
  onClose,
}: {
  projectId: string;
  worktree: string;
  sessionLive: boolean;
  onClose: () => void;
}) {
  const t = useT();
  const { toast } = useApp();
  const [info, setInfo] = useState<MergeInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [changesOpen, setChangesOpen] = useState(false);
  const [confirmMerge, setConfirmMerge] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [deleteBranch, setDeleteBranch] = useState(true);
  const [outcome, setOutcome] = useState<MergeOutcome | null>(null);
  const [removed, setRemoved] = useState(false);

  const load = useCallback(() => {
    api.gitMergeInfo(projectId, worktree).then(
      (i) => {
        setInfo(i);
        setError(null);
      },
      (e) => setError(errorMessage(e)),
    );
  }, [projectId, worktree]);
  useEffect(load, [load]);

  const merged = outcome?.result === "merged";
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={t("settings.worktree.title")} description={worktree} width="max-w-3xl">
      {error && <div className="mb-2 text-xs text-danger">{error}</div>}
      {removed ? (
        <div className="py-6 text-center text-sm text-fg-muted">{t("settings.worktree.removed")}</div>
      ) : !info && !error ? (
        <div className="flex justify-center py-10"><Spinner /></div>
      ) : info ? (
        <div className="space-y-3 text-xs">
          <div className="flex flex-wrap items-center gap-2 text-[13px]">
            <span className="rounded border border-border px-1.5 py-0.5 font-mono">{info.branch}</span>
            <span className="text-fg-subtle">→</span>
            <span className="rounded border border-border px-1.5 py-0.5 font-mono">{info.base}</span>
            <span className={merged ? "hidden" : "text-fg-subtle"}>
              {t("settings.worktree.toMerge", { n: info.ahead })}{info.behind > 0 ? t("settings.worktree.behind", { base: info.base, n: info.behind }) : ""}
            </span>
          </div>

          {outcome?.result === "merged" && (
            <div className="flex items-start gap-2 rounded-md border border-success/40 bg-success/10 p-2.5" role="status">
              <CheckCircle2 className="mt-0.5 size-3.5 shrink-0 text-success" />
              <span>{t("settings.worktree.merged", { base: info.base, hash: outcome.hash.slice(0, 12), path: info.mainPath })}</span>
            </div>
          )}
          {outcome?.result === "conflict" && (
            <div className="rounded-md border border-danger/40 bg-danger/10 p-2.5" role="alert">
              <div className="mb-1 font-medium text-fg">{t("settings.worktree.conflicts", { base: info.base })}</div>
              <ul className="mb-1 font-mono text-[11px]">{outcome.files.map((f) => <li key={f}>{f}</li>)}</ul>
              <div className="text-fg-muted">
                {t("settings.worktree.conflictsHelp", { base: info.base, branch: info.branch })}
              </div>
            </div>
          )}

          {!merged && info.blockers.length > 0 && (
            <div className="flex items-start gap-2 rounded-md border border-warning/40 bg-warning/10 p-2.5">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warning" />
              <ul>{info.blockers.map((b) => <li key={b}>{b}.</li>)}</ul>
            </div>
          )}
          {!merged && !outcome && info.ahead > 0 && info.predictedConflicts !== null && (
            info.predictedConflicts.length > 0 ? (
              <div className="rounded-md border border-danger/40 bg-danger/10 p-2.5" role="alert">
                <div className="mb-1 flex items-center gap-1.5 font-medium text-fg"><AlertTriangle className="size-3.5 text-danger" /> {t("overlaps.mergePredicted")}</div>
                <ul className="mb-1 font-mono text-[11px]">{info.predictedConflicts.map((f) => <li key={f}>{f}</li>)}</ul>
                <div className="text-fg-muted">{t("overlaps.mergePredictedHelp", { base: info.base, branch: info.branch })}</div>
              </div>
            ) : (
              <div className="flex items-center gap-1.5 text-fg-muted">
                <CheckCircle2 className="size-3.5 text-success" /> {t("overlaps.mergeClean")}
              </div>
            )
          )}
          {info.worktreeUntracked > 0 && (
            <div className="text-fg-muted">
              {t("settings.worktree.untracked", { n: info.worktreeUntracked })}
            </div>
          )}

          {info.commits.length > 0 && !merged && (
            <div>
              <div className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-fg-subtle">{t("settings.worktree.commits")}</div>
              <ul className="max-h-40 overflow-y-auto rounded-md border border-border">
                {info.commits.map((c) => (
                  <li key={c.hash} className="flex gap-2 border-b border-border px-2 py-1 last:border-0">
                    <span className="font-mono text-fg-subtle">{c.short}</span>
                    <span className="truncate">{c.subject}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
          {info.stat.trim() && !merged && (
            <pre className="selectable max-h-40 overflow-auto rounded-md border border-border bg-bg-subtle p-2 font-mono text-[11px]">{info.stat}</pre>
          )}

          <div className="flex flex-wrap gap-2 pt-1">
            <Button size="sm" variant="secondary" onClick={() => setChangesOpen(true)}>
              <FileDiff /> {t("settings.worktree.reviewChanges")}
            </Button>
            {!merged && (
              <Button size="sm" variant="primary" disabled={info.blockers.length > 0} onClick={() => setConfirmMerge(true)}>
                <GitMerge /> {t("settings.worktree.mergeInto", { base: info.base })}
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              className="ml-auto"
              disabled={sessionLive}
              title={sessionLive ? t("settings.worktree.stopFirst") : undefined}
              onClick={() => setConfirmRemove(true)}
            >
              <Trash2 /> {t("settings.worktree.removeButton")}
            </Button>
          </div>
        </div>
      ) : null}

      {changesOpen && (
        <ChangesDialog projectId={projectId} worktree={worktree} onClose={() => { setChangesOpen(false); load(); }} onCommitted={load} />
      )}
      {info && (
        <ConfirmDialog
          open={confirmMerge}
          onOpenChange={setConfirmMerge}
          title={t("settings.worktree.mergeTitle", { branch: info.branch, base: info.base })}
          confirmLabel={t("settings.worktree.mergeLabel")}
          body={
            <>
              {t("settings.worktree.mergeRuns")} <code>git merge --no-ff {info.branch}</code> {t("settings.worktree.mergeIn")} <b>{info.mainPath}</b> {t("settings.worktree.mergeCommits", { n: info.ahead, base: info.base })}
            </>
          }
          onConfirm={async () => {
            try {
              const o = await api.gitMerge(projectId, worktree, info.branch, info.base);
              setOutcome(o);
              if (o.result === "merged") toast({ kind: "success", title: t("settings.worktree.mergedToast", { base: info.base }) });
            } catch (e) {
              toast({ kind: "error", title: t("settings.worktree.mergeFailed"), body: errorMessage(e) });
            }
            load();
          }}
        />
      )}
      <ConfirmDialog
        open={confirmRemove}
        onOpenChange={setConfirmRemove}
        title={t("settings.worktree.removeTitle")}
        danger
        confirmLabel={t("settings.worktree.removeLabel")}
        body={
          <div className="space-y-2">
            <p>{t("settings.worktree.removeBody", { path: worktree })}</p>
            {info && (
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={deleteBranch} onChange={(e) => setDeleteBranch(e.target.checked)} />
                {t("settings.worktree.alsoDelete", { branch: info.branch })}
              </label>
            )}
          </div>
        }
        onConfirm={async () => {
          try {
            const r = await api.gitWorktreeRemove(projectId, worktree, deleteBranch);
            setRemoved(true);
            if (deleteBranch && !r.branchDeleted) {
              toast({ kind: "info", title: t("settings.worktree.removedKept"), body: r.branchMessage ?? undefined });
            } else {
              toast({ kind: "success", title: r.branchDeleted ? t("settings.worktree.removedBoth") : t("settings.worktree.removedToast") });
            }
          } catch (e) {
            toast({ kind: "error", title: t("settings.worktree.removeFailed"), body: errorMessage(e) });
          }
        }}
      />
    </Dialog>
  );
}

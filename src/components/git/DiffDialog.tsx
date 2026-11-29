import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { useT } from "../../i18n";
import { Dialog, Spinner } from "../ui";

export function DiffView({ diff }: { diff: string }) {
  const t = useT();
  if (!diff.trim()) return <div className="py-8 text-center text-xs text-fg-subtle">{t("layout.diff.none")}</div>;
  return (
    <pre className="selectable overflow-x-auto rounded-md border border-border bg-bg-subtle p-3 font-mono text-[11.5px] leading-[1.55]">
      {diff.split("\n").map((l, i) => {
        const color = l.startsWith("+++") || l.startsWith("---")
          ? "var(--fg-muted)"
          : l.startsWith("+")
            ? "var(--success)"
            : l.startsWith("-")
              ? "var(--danger)"
              : l.startsWith("@@")
                ? "var(--info)"
                : l.startsWith("diff ")
                  ? "var(--fg)"
                  : "var(--fg-muted)";
        const bg = l.startsWith("+") && !l.startsWith("+++") ? "color-mix(in srgb, var(--success) 8%, transparent)" : l.startsWith("-") && !l.startsWith("---") ? "color-mix(in srgb, var(--danger) 8%, transparent)" : undefined;
        return (
          <div key={i} style={{ color, background: bg }} className="whitespace-pre px-1">
            {l || " "}
          </div>
        );
      })}
    </pre>
  );
}

export function DiffDialog({ projectId, worktree, file, onClose }: { projectId: string; worktree?: string; file?: string; onClose: () => void }) {
  const t = useT();
  const [diff, setDiff] = useState<string | null>(null);
  const [staged, setStaged] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    Promise.all([api.gitDiff(projectId, file, false, worktree), api.gitDiff(projectId, file, true, worktree)]).then(
      ([u, s]) => {
        setDiff(u);
        setStaged(s);
      },
      (e) => setError(errorMessage(e)),
    );
  }, [projectId, worktree, file]);
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={file ?? t("layout.diff.title")} description={t("layout.diff.readOnly")} width="max-w-4xl">
      {error && <div className="text-xs text-danger">{error}</div>}
      {diff === null && !error ? (
        <div className="flex justify-center py-10"><Spinner /></div>
      ) : (
        <div className="space-y-4">
          {staged.trim() && (
            <div>
              <div className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-fg-subtle">{t("layout.diff.staged")}</div>
              <DiffView diff={staged} />
            </div>
          )}
          <div>
            {staged.trim() && <div className="mb-1 text-[11px] font-semibold uppercase tracking-wider text-fg-subtle">{t("layout.diff.unstaged")}</div>}
            <DiffView diff={diff ?? ""} />
          </div>
        </div>
      )}
    </Dialog>
  );
}

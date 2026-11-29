import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { api, errorMessage, isTauri } from "../lib/api";
import type { CodexHooksStatus } from "../lib/types";
import { useApp } from "../stores/app";
import { Button, ConfirmDialog } from "./ui";

/** Current state of DevCorePilot's Codex hooks (null while unknown). */
export function useCodexHooks(enabled = true) {
  const [status, setStatus] = useState<CodexHooksStatus | null>(null);
  useEffect(() => {
    if (!enabled || !isTauri) return;
    api.codexHooksStatus().then(setStatus, () => setStatus(null));
  }, [enabled]);
  return [status, setStatus] as const;
}

/**
 * Opt-in Codex hooks (TD-025). Writing them is an explicit action; running them requires the
 * user to trust them in Codex itself (`/hooks`). DevCorePilot never trusts them for the user.
 */
export function CodexHooksSetting() {
  const { toast } = useApp();
  const [status, setStatus] = useCodexHooks();
  const [confirm, setConfirm] = useState<"install" | "uninstall" | null>(null);

  const state = !status
    ? "Unknown"
    : status.unreadable
      ? "hooks.json is not valid JSON — DevCorePilot leaves it alone"
      : status.installed
        ? "Installed"
        : status.outdated
          ? "Installed for another DevCorePilot location — reinstall"
          : "Not installed";

  return (
    <div className="rounded-md border border-border p-3 text-xs">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <div className="text-[13px] text-fg">Codex hooks (optional)</div>
          <div className="mt-0.5 text-fg-subtle">
            Measured “needs approval” and “working” states, the session id from the start, and turn-end delivery of queued prompts for Codex.
          </div>
          <div className="mt-1 text-fg-muted" role="status">
            {state}
            {status && status.otherHooks > 0 && ` · ${status.otherHooks} other hook${status.otherHooks === 1 ? "" : "s"} in the file, kept as they are`}
          </div>
        </div>
        <div className="flex shrink-0 gap-2">
          {status && (status.installed || status.outdated) && (
            <Button size="sm" variant="ghost" onClick={() => setConfirm("uninstall")}>Remove</Button>
          )}
          <Button size="sm" variant="secondary" disabled={!status || status.unreadable || status.installed} onClick={() => setConfirm("install")}>
            {status?.outdated ? "Reinstall…" : "Install…"}
          </Button>
        </div>
      </div>
      {status && (status.installed || status.outdated) && (
        <div className="mt-2 rounded border border-border bg-bg-subtle p-2 text-fg-muted">
          Codex runs these hooks only after <b className="text-fg">you</b> trust them: in a Codex session type <code>/hooks</code>, review the
          DevCorePilot entries and trust them. Until then Codex skips them and its statuses stay estimated.{" "}
          <button className="text-accent hover:underline" onClick={() => void revealItemInDir(status.path)}>Show hooks.json</button>
        </div>
      )}
      <ConfirmDialog
        open={confirm === "install"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title="Install DevCorePilot's Codex hooks?"
        confirmLabel="Install"
        body={
          <div className="space-y-2">
            <p>
              DevCorePilot adds four hooks (SessionStart, UserPromptSubmit, PermissionRequest, Stop) to <code className="break-all">{status?.path}</code>. Your other hooks are kept and a
              backup of the file is saved next to it.
            </p>
            <p>
              The hooks call DevCorePilot, which only reads the events of sessions it launched: for any other Codex session they do nothing. They never
              answer an approval request.
            </p>
            <p>Codex will list them in <code>/hooks</code>: they run only after you trust them there. DevCorePilot does not trust them for you.</p>
          </div>
        }
        onConfirm={async () => {
          try {
            setStatus(await api.codexHooksInstall());
            toast({ kind: "success", title: "Codex hooks installed", body: "Trust them in Codex with /hooks to activate them." });
          } catch (e) {
            toast({ kind: "error", title: "Codex hooks not installed", body: errorMessage(e) });
          }
        }}
      />
      <ConfirmDialog
        open={confirm === "uninstall"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title="Remove DevCorePilot's Codex hooks?"
        confirmLabel="Remove"
        body="Only DevCorePilot's entries are removed from hooks.json (a backup is saved). Codex statuses go back to estimated."
        onConfirm={async () => {
          try {
            setStatus(await api.codexHooksUninstall());
          } catch (e) {
            toast({ kind: "error", title: "Codex hooks not removed", body: errorMessage(e) });
          }
        }}
      />
    </div>
  );
}

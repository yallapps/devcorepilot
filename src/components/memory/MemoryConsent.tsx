import { ShieldCheck } from "lucide-react";
import { useState } from "react";
import { api, errorMessage } from "../../lib/api";
import type { AiMemoryStatus } from "../../lib/types";
import { useApp } from "../../stores/app";
import { Button, Dialog } from "../ui";

/**
 * Explicit consent for AI memory. Nothing is summarized before the user accepts these terms;
 * turning the feature off withdraws consent (it is asked again next time).
 */
export function MemoryConsentDialog({
  open,
  onOpenChange,
  onEnabled,
}: {
  open: boolean;
  onOpenChange: (o: boolean) => void;
  onEnabled: (s: AiMemoryStatus) => void;
}) {
  const toast = useApp((s) => s.toast);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title="Turn on AI memory?"
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>Not now</Button>
          <Button
            variant="primary"
            loading={busy}
            onClick={async () => {
              setBusy(true);
              try {
                onEnabled(await api.aiMemorySetEnabled(true, true));
                onOpenChange(false);
              } catch (e) {
                toast({ kind: "error", title: "AI memory not enabled", body: errorMessage(e) });
              } finally {
                setBusy(false);
              }
            }}
          >
            <ShieldCheck /> I agree, turn it on
          </Button>
        </>
      }
    >
      <div className="space-y-2 text-[13px] text-fg-muted">
        <p>
          When a session ends, DevCorePilot asks <b className="text-fg">your own agent CLI</b> (Claude Code with a small model, or Codex) to
          write a short structured summary: decisions, corrections, tasks, discoveries, preferences.
        </p>
        <ul className="list-disc space-y-1 pl-5">
          <li><b className="text-fg">The conversation is sent to the provider</b> (Anthropic or OpenAI) through your account, like any message you type. It uses your plan's quota.</li>
          <li>The summary runs on a throw-away copy of the conversation, without tools, and is not saved in your agent's history.</li>
          <li>Summaries are stored <b className="text-fg">only on this computer</b>. You can read, edit, pin or delete each one.</li>
          <li>New sessions in the same project are offered the most relevant notes (you can untick it per session). Agents can also search them through a local, read-only MCP server.</li>
          <li>Automatic summaries pause when a usage window is above 80%. You can turn the feature off at any time; this withdraws your consent.</li>
        </ul>
      </div>
    </Dialog>
  );
}

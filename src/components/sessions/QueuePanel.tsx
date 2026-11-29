import { ArrowDown, ArrowUp, Check, Keyboard, ListOrdered, Pencil, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useT } from "../../i18n";
import { api, errorMessage, onSessionUpdated } from "../../lib/api";
import type { QueueItem, Session } from "../../lib/types";
import { useApp } from "../../stores/app";
import { useCodexHooks } from "../CodexHooks";
import { Button, IconButton, Switch, Textarea, Tooltip } from "../ui";

/**
 * Prompt queue. A queued prompt is typed into the terminal only when the user clicks "Type next
 * now" (they can see the screen): a measured Ready state does not prove the agent's input box has
 * focus, since Claude Code can show its own menus after a turn without any documented event.
 */
export function QueuePanel({ session }: { session: Session }) {
  const t = useT();
  const { toast, settings, setSetting } = useApp();
  // Turn-end delivery (TD-023): Claude Code only, through its documented Stop hook.
  const turnEndKey = `queue.auto.${session.id}`;
  const turnEnd = settings[turnEndKey] === true;
  // Codex: only once DevCorePilot's Codex hooks are installed (and trusted by the user in Codex).
  const [codexHooks] = useCodexHooks(session.provider === "codex");
  const canTurnEnd = session.provider === "claude-code" || (session.provider === "codex" && Boolean(codexHooks?.installed));
  const [items, setItems] = useState<QueueItem[]>([]);
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [editText, setEditText] = useState("");
  const inflight = useRef(false);

  const load = useCallback(() => api.queueList(session.id).then(setItems, () => {}), [session.id]);
  useEffect(() => void load(), [load]);
  // Broadcast and scheduled prompts are added from elsewhere: refresh on session activity.
  useEffect(() => {
    const un = onSessionUpdated((s) => s.id === session.id && void load());
    return () => void un.then((f) => f());
  }, [session.id, load]);

  const pending = items.filter((i) => i.status === "pending");
  // Usage ceiling (measured provider quota): queued prompts wait until the window resets.
  const quota = useApp((s) => s.quota);
  const paused = Boolean(quota?.paused);
  const canSend = session.live && session.status === "ready" && session.statusConfidence === "measured" && !paused;

  const sendNext = useCallback(async () => {
    if (inflight.current) return;
    inflight.current = true;
    try {
      await api.queueSendNext(session.id);
      await load();
    } catch (e) {
      toast({ kind: "error", title: t("sessions.queue.notSent"), body: errorMessage(e) });
    } finally {
      inflight.current = false;
    }
  }, [session.id, load, toast, t]);

  const add = async () => {
    if (!draft.trim()) return;
    try {
      await api.queueAdd(session.id, draft);
      setDraft("");
      await load();
    } catch (e) {
      toast({ kind: "error", title: t("sessions.queue.cannotQueue"), body: errorMessage(e) });
    }
  };

  const move = async (idx: number, dir: -1 | 1) => {
    const ids = pending.map((p) => p.id);
    const j = idx + dir;
    if (j < 0 || j >= ids.length) return;
    [ids[idx], ids[j]] = [ids[j], ids[idx]];
    await api.queueReorder(session.id, ids);
    await load();
  };

  return (
    <div className="flex h-full flex-col border-t border-border bg-bg-subtle">
      <div className="flex h-9 items-center gap-2 border-b border-border px-3">
        <ListOrdered className="size-3.5 text-fg-subtle" />
        <span className="text-xs font-medium">{t("sessions.queue.title")}</span>
        <span className="text-[11px] text-fg-subtle">{t("sessions.queue.pending", { n: pending.length })}</span>
        <div className="ml-auto flex items-center gap-2">
          <Tooltip
            label={
              canTurnEnd
                ? session.provider === "codex"
                  ? t("sessions.queue.tipCodexOn")
                  : t("sessions.queue.tipClaudeOn")
                : session.provider === "codex"
                  ? t("sessions.queue.tipCodexOff")
                  : t("sessions.queue.tipUnavailable")
            }
          >
            <label className="flex items-center gap-1.5 text-[11px] text-fg-muted">
              {t("sessions.queue.deliverAtEnd")}
              <Switch checked={canTurnEnd && turnEnd} disabled={!canTurnEnd} onCheckedChange={(v) => void setSetting(turnEndKey, v)} />
            </label>
          </Tooltip>
          <Tooltip
            label={
              canSend
                ? t("sessions.queue.tipSendOn")
                : t("sessions.queue.tipSendOff")
            }
          >
            <span>
              <Button size="sm" variant="secondary" disabled={!canSend || pending.length === 0} onClick={sendNext}>
                <Keyboard /> {t("sessions.queue.typeNext")}
              </Button>
            </span>
          </Tooltip>
        </div>
      </div>
      {pending.length > 0 && (
        <div className="border-b border-border px-3 py-1.5 text-[11px] text-fg-subtle">
          {canTurnEnd
            ? turnEnd
              ? t("sessions.queue.infoAuto")
              : t("sessions.queue.infoMarked")
            : t("sessions.queue.infoManual")}
        </div>
      )}
      {paused && (
        <div className="border-b border-border px-3 py-1.5 text-[11px] text-danger" role="status">
          {t("sessions.queue.paused", { ceiling: quota?.ceiling ?? "" })}
        </div>
      )}
      {!session.statusConfidence || (session.provider === "codex" && session.statusConfidence === "estimated") ? (
        <div className="border-b border-border px-3 py-1.5 text-[11px] text-fg-subtle">
          {t("sessions.queue.codexFirst")}
        </div>
      ) : null}
      <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2">
        {items.length === 0 && <div className="py-3 text-center text-[11px] text-fg-subtle">{t("sessions.queue.empty")}</div>}
        {items.map((it) => {
          const idx = pending.findIndex((p) => p.id === it.id);
          return (
            <div key={it.id} className="group mb-1.5 flex items-start gap-2 rounded-md border border-border bg-panel px-2 py-1.5">
              <span className="mt-0.5 w-4 shrink-0 text-center text-[10px] text-fg-subtle">
                {it.status === "sent" ? <Check className="size-3 text-success" /> : idx + 1}
              </span>
              {editing === it.id ? (
                <div className="flex-1">
                  <Textarea rows={3} value={editText} onChange={(e) => setEditText(e.target.value)} className="text-xs" />
                  <div className="mt-1 flex justify-end gap-1">
                    <IconButton label={t("common.cancel")} onClick={() => setEditing(null)}><X /></IconButton>
                    <IconButton
                      label={t("common.save")}
                      onClick={async () => {
                        try {
                          await api.queueUpdate(it.id, editText);
                          setEditing(null);
                          await load();
                        } catch (e) {
                          toast({ kind: "error", title: t("sessions.queue.cannotEdit"), body: errorMessage(e) });
                        }
                      }}
                    >
                      <Check />
                    </IconButton>
                  </div>
                </div>
              ) : (
                <div className={`selectable line-clamp-3 flex-1 whitespace-pre-wrap text-xs ${it.status === "sent" ? "text-fg-subtle line-through decoration-fg-subtle/40" : "text-fg"}`}>
                  {it.autoDeliver && it.status === "pending" && canTurnEnd && (
                    <span className="mr-1.5 rounded border border-accent/40 px-1 py-px text-[10px] text-accent">{t("sessions.queue.turnEnd")}</span>
                  )}
                  {it.body}
                </div>
              )}
              {it.status === "pending" && editing !== it.id && (
                <div className="flex shrink-0 opacity-0 transition-opacity group-hover:opacity-100">
                  <IconButton label={t("sessions.queue.moveUp")} disabled={idx === 0} onClick={() => void move(idx, -1)}><ArrowUp /></IconButton>
                  <IconButton label={t("sessions.queue.moveDown")} disabled={idx === pending.length - 1} onClick={() => void move(idx, 1)}><ArrowDown /></IconButton>
                  <IconButton label={t("common.edit")} onClick={() => { setEditing(it.id); setEditText(it.body); }}><Pencil /></IconButton>
                  <IconButton label={t("common.remove")} onClick={async () => { await api.queueRemove(it.id); await load(); }}><Trash2 /></IconButton>
                </div>
              )}
            </div>
          );
        })}
      </div>
      <div className="flex items-end gap-2 border-t border-border p-2">
        <Textarea
          rows={2}
          value={draft}
          placeholder={t("sessions.queue.placeholder")}
          className="text-xs"
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void add();
          }}
        />
        <Button size="sm" variant="primary" disabled={!draft.trim()} onClick={add}>
          {t("common.add")}
        </Button>
      </div>
    </div>
  );
}

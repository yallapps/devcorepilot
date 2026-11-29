import { CalendarClock, Check, FolderTree, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useT, type MessageKey, dateLocale } from "../../i18n";
import { api, errorMessage } from "../../lib/api";
import type { BroadcastResult, ScheduledPrompt, Session, SessionColor, SessionGroup } from "../../lib/types";
import { cn, SESSION_COLORS } from "../../lib/utils";
import { selectSessionsSorted, useApp } from "../../stores/app";
import { ProviderMark } from "../badges";
import { Button, Dialog, IconButton, Input, Select, Switch, Textarea } from "../ui";

/** Groups as an indented list (sub-groups under their parent). */
export function flattenGroups(groups: SessionGroup[]): { group: SessionGroup; depth: number }[] {
  const out: { group: SessionGroup; depth: number }[] = [];
  const walk = (parent: string | null, depth: number) => {
    groups
      .filter((g) => g.parentId === parent)
      .sort((a, b) => a.sortOrder - b.sortOrder || a.name.localeCompare(b.name))
      .forEach((g) => {
        out.push({ group: g, depth });
        walk(g.id, depth + 1);
      });
  };
  walk(null, 0);
  return out;
}

export function ColorPicker({ value, onChange }: { value: SessionColor | null; onChange: (c: SessionColor | null) => void }) {
  const t = useT();
  return (
    <div className="flex items-center gap-1.5" role="radiogroup" aria-label={t("sessions.org.color")}>
      <button
        role="radio"
        aria-checked={value == null}
        aria-label={t("sessions.org.noColor")}
        onClick={() => onChange(null)}
        className={cn("size-5 rounded-full border border-border-strong", value == null && "ring-2 ring-accent ring-offset-1 ring-offset-bg")}
      />
      {(Object.keys(SESSION_COLORS) as SessionColor[]).map((c) => (
        <button
          key={c}
          role="radio"
          aria-checked={value === c}
          aria-label={c}
          onClick={() => onChange(c)}
          className={cn("size-5 rounded-full", value === c && "ring-2 ring-accent ring-offset-1 ring-offset-bg")}
          style={{ background: SESSION_COLORS[c] }}
        />
      ))}
    </div>
  );
}

/** Group, color and pin of one session, plus creating groups and sub-groups. */
export function OrganizeDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const t = useT();
  const { upsertSession, toast } = useApp();
  const [groups, setGroups] = useState<SessionGroup[]>([]);
  const [newGroup, setNewGroup] = useState("");
  const [parent, setParent] = useState("");
  const load = () => api.groupsList().then(setGroups, () => {});
  useEffect(() => void load(), []);
  const run = async (f: () => Promise<Session>) => {
    try {
      const s = await f();
      upsertSession({ ...s, live: session.live });
    } catch (e) {
      toast({ kind: "error", title: t("sessions.org.notChanged"), body: errorMessage(e) });
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={t("sessions.org.title", { name: session.name })} width="max-w-lg" footer={<Button onClick={onClose}>{t("sessions.org.done")}</Button>}>
      <div className="space-y-4 text-xs">
        <label className="flex items-center justify-between">
          <span className="text-[13px]">{t("sessions.org.pinned")}</span>
          <Switch checked={session.pinned} onCheckedChange={(v) => void run(() => api.sessionSetPinned(session.id, v))} />
        </label>
        <div className="flex items-center justify-between">
          <span className="text-[13px]">{t("sessions.org.color")}</span>
          <ColorPicker value={session.color} onChange={(c) => void run(() => api.sessionSetColor(session.id, c))} />
        </div>
        <div>
          <div className="mb-1 text-[13px]">{t("sessions.org.group")}</div>
          <Select className="w-full" value={session.groupId ?? ""} onChange={(e) => void run(() => api.sessionSetGroup(session.id, e.target.value || null))} aria-label={t("sessions.org.group")}>
            <option value="">{t("sessions.org.noGroup")}</option>
            {flattenGroups(groups).map(({ group, depth }) => (
              <option key={group.id} value={group.id}>{"  ".repeat(depth * 2)}{group.name}</option>
            ))}
          </Select>
        </div>
        <div className="rounded-md border border-border p-2.5">
          <div className="mb-1.5 flex items-center gap-1.5 font-medium"><FolderTree className="size-3.5" /> {t("sessions.org.newGroup")}</div>
          <div className="flex gap-2">
            <Input value={newGroup} maxLength={100} placeholder={t("sessions.org.namePlaceholder")} onChange={(e) => setNewGroup(e.target.value)} />
            <Select className="w-44" value={parent} onChange={(e) => setParent(e.target.value)} aria-label={t("sessions.org.parentGroup")}>
              <option value="">{t("sessions.org.topLevel")}</option>
              {flattenGroups(groups).map(({ group, depth }) => (
                <option key={group.id} value={group.id}>{"  ".repeat(depth * 2)}{t("sessions.org.inside", { name: group.name })}</option>
              ))}
            </Select>
            <Button
              size="sm"
              disabled={!newGroup.trim()}
              onClick={async () => {
                try {
                  const g = await api.groupCreate(newGroup, parent || null);
                  setNewGroup("");
                  await load();
                  await run(() => api.sessionSetGroup(session.id, g.id));
                } catch (e) {
                  toast({ kind: "error", title: t("sessions.org.groupNotCreated"), body: errorMessage(e) });
                }
              }}
            >
              <Plus /> {t("sessions.org.add")}
            </Button>
          </div>
        </div>
      </div>
    </Dialog>
  );
}

/** Send one prompt to several running sessions; never sent to an agent that is not measured-Ready. */
export function BroadcastDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const t = useT();
  const { sessions, toast } = useApp();
  const live = selectSessionsSorted(sessions).filter((s) => s.live);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [text, setText] = useState("");
  const [results, setResults] = useState<BroadcastResult[] | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (open) {
      setResults(null);
      setPicked(new Set(live.map((s) => s.id)));
    }
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  const toggle = (id: string) => setPicked((p) => {
    const n = new Set(p);
    if (n.has(id)) n.delete(id);
    else n.add(id);
    return n;
  });
  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("sessions.bc.title")}
      width="max-w-xl"
      footer={
        <>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>{t("common.close")}</Button>
          <Button
            variant="primary"
            loading={busy}
            disabled={!text.trim() || picked.size === 0}
            onClick={async () => {
              setBusy(true);
              try {
                setResults(await api.broadcastPrompt([...picked], text));
              } catch (e) {
                toast({ kind: "error", title: t("sessions.bc.notQueued"), body: errorMessage(e) });
              } finally {
                setBusy(false);
              }
            }}
          >
            {t("sessions.bc.queueIn", { n: picked.size })}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-xs">
        <Textarea rows={4} value={text} maxLength={20000} placeholder={t("sessions.bc.promptPlaceholder")} onChange={(e) => setText(e.target.value)} aria-label={t("sessions.bc.prompt")} />
        <div className="max-h-64 overflow-y-auto rounded-md border border-border">
          {live.length === 0 && <div className="p-3 text-fg-subtle">{t("sessions.bc.noRunning")}</div>}
          {live.map((s) => {
            const r = results?.find((x) => x.sessionId === s.id);
            return (
              <label key={s.id} className="flex items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
                <input type="checkbox" checked={picked.has(s.id)} onChange={() => toggle(s.id)} aria-label={s.name} />
                <ProviderMark provider={s.provider} size={14} />
                <span className="flex-1 truncate">{s.name}</span>
                <span className="text-fg-subtle">{t(`status.${s.status}` as MessageKey)}{s.statusConfidence === "estimated" ? ` ${t("sessions.bc.estimated")}` : ""}</span>
                {r && (
                  <span className={cn("ml-2", r.outcome === "queued" ? "text-success" : "text-danger")} title={r.message ?? undefined}>
                    {r.outcome}
                  </span>
                )}
              </label>
            );
          })}
        </div>
        <p className="text-[11px] text-fg-subtle">
          {t("sessions.bc.help")}
        </p>
      </div>
    </Dialog>
  );
}

/** Scheduled prompts of one session. */
export function ScheduleDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const t = useT();
  const toast = useApp((s) => s.toast);
  const [items, setItems] = useState<ScheduledPrompt[]>([]);
  const [body, setBody] = useState("");
  const [when, setWhen] = useState(() => {
    const d = new Date(Date.now() + 60 * 60 * 1000);
    d.setSeconds(0, 0);
    return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
  });
  const [repeat, setRepeat] = useState<ScheduledPrompt["repeat"]>("once");
  const load = () => api.scheduleList(session.id).then(setItems, () => {});
  useEffect(() => void load(), []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()} title={t("sessions.sch.title", { name: session.name })} width="max-w-xl" footer={<Button onClick={onClose}>{t("sessions.org.done")}</Button>}>
      <div className="space-y-3 text-xs">
        <Textarea rows={3} value={body} maxLength={20000} placeholder={t("sessions.sch.promptPlaceholder")} onChange={(e) => setBody(e.target.value)} aria-label={t("sessions.sch.prompt")} />
        <div className="flex gap-2">
          <Input type="datetime-local" value={when} onChange={(e) => setWhen(e.target.value)} aria-label={t("sessions.sch.when")} />
          <Select className="w-40" value={repeat} onChange={(e) => setRepeat(e.target.value as ScheduledPrompt["repeat"])} aria-label={t("sessions.sch.repeat")}>
            <option value="once">{t("sessions.sch.once")}</option>
            <option value="daily">{t("sessions.sch.daily")}</option>
            <option value="weekdays">{t("sessions.sch.weekdays")}</option>
          </Select>
          <Button
            size="sm"
            variant="primary"
            disabled={!body.trim() || !when}
            onClick={async () => {
              try {
                await api.scheduleCreate(session.id, body, new Date(when).toISOString(), repeat);
                setBody("");
                await load();
              } catch (e) {
                toast({ kind: "error", title: t("sessions.sch.notScheduled"), body: errorMessage(e) });
              }
            }}
          >
            <CalendarClock /> {t("sessions.sch.schedule")}
          </Button>
        </div>
        <p className="text-[11px] text-fg-subtle">
          {t("sessions.sch.help")}
        </p>
        <div className="rounded-md border border-border">
          {items.length === 0 && <div className="p-3 text-fg-subtle">{t("sessions.sch.nothing")}</div>}
          {items.map((p) => (
            <div key={p.id} className="flex items-center gap-2 border-b border-border px-3 py-2 last:border-b-0">
              <span className="w-20 shrink-0 text-fg-subtle">{p.status === "pending" ? t(`sessions.sch.${p.repeat}` as MessageKey) : p.status === "sent" ? t("sessions.sch.queued") : p.status}</span>
              <span className="flex-1 truncate">{p.body}</span>
              <span className="shrink-0 text-fg-subtle">{new Date(p.status === "pending" ? p.nextRunAt : (p.lastRunAt ?? p.nextRunAt)).toLocaleString(dateLocale())}</span>
              {p.status === "pending" ? (
                <IconButton label={t("common.cancel")} onClick={async () => { await api.scheduleCancel(p.id); await load(); }}><Trash2 /></IconButton>
              ) : (
                p.status === "sent" && <Check className="size-3.5 text-success" />
              )}
            </div>
          ))}
        </div>
      </div>
    </Dialog>
  );
}

/** Markdown export with a printable view (Print → “Save as PDF”). */
export function ExportDialog({ session, onClose }: { session: Session; onClose: () => void }) {
  const t = useT();
  const toast = useApp((s) => s.toast);
  const [md, setMd] = useState<string | null>(null);
  useEffect(() => {
    api.sessionExportMarkdown(session.id).then(setMd, (e) => toast({ kind: "error", title: t("sessions.exp.failed"), body: errorMessage(e) }));
  }, [session.id, toast]); // eslint-disable-line react-hooks/exhaustive-deps
  const print = () => {
    document.body.classList.add("printing");
    window.print();
    window.setTimeout(() => document.body.classList.remove("printing"), 500);
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("sessions.exp.title")}
      width="max-w-3xl"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>{t("common.close")}</Button>
          <Button onClick={print} disabled={!md}>{t("sessions.exp.print")}</Button>
          <Button
            variant="primary"
            disabled={!md}
            onClick={async () => {
              const { save } = await import("@tauri-apps/plugin-dialog");
              const path = await save({ defaultPath: `${session.name.replace(/[\\/:*?"<>|]/g, "_")}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
              if (!path) return;
              try {
                await api.sessionExportFile(session.id, path);
                toast({ kind: "success", title: t("sessions.exp.exported"), body: path });
              } catch (e) {
                toast({ kind: "error", title: t("sessions.exp.failed"), body: errorMessage(e) });
              }
            }}
          >
            {t("sessions.exp.saveMd")}
          </Button>
        </>
      }
    >
      <pre className="print-area selectable max-h-[60vh] overflow-auto whitespace-pre-wrap rounded-md border border-border bg-bg p-3 font-mono text-[12px] text-fg">{md ?? "…"}</pre>
    </Dialog>
  );
}

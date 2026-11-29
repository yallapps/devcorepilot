import { Brain, Copy, History, Pencil, Pin, PinOff, Plus, Search, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { MemoryConsentDialog } from "../components/memory/MemoryConsent";
import { Button, Card, ConfirmDialog, Dialog, EmptyState, IconButton, Input, PageHeader, Select, Spinner, Textarea } from "../components/ui";
import { tr, useT, type MessageKey, dateLocale } from "../i18n";
import { api, errorMessage, onMemoryBackfill, onMemoryUpdated } from "../lib/api";
import { copyText } from "../lib/clipboard";
import type { AiMemory, AiMemoryItem, AiMemoryKind, AiMemoryStatus, BackfillProgress } from "../lib/types";
import { cn } from "../lib/utils";
import { useApp } from "../stores/app";

const KIND_KEY = {
  decision: "pages.memory.kind.decision",
  correction: "pages.memory.kind.correction",
  task: "pages.memory.kind.task",
  discovery: "pages.memory.kind.discovery",
  preference: "pages.memory.kind.preference",
} as const satisfies Record<AiMemoryKind, MessageKey>;

/** Items as editable text: one per line, "kind: text" ("[x] task: …" when done). */
export function itemsToText(items: AiMemoryItem[]): string {
  return items.map((i) => `${i.done ? "[x] " : ""}${i.kind}: ${i.text}`).join("\n");
}

export function textToItems(text: string): AiMemoryItem[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => {
      const done = /^\[x\]\s*/i.test(l);
      const rest = l.replace(/^\[x\]\s*/i, "");
      const m = rest.match(/^(decision|correction|task|discovery|preference)\s*:\s*(.+)$/i);
      return m
        ? { kind: m[1].toLowerCase() as AiMemoryKind, text: m[2].trim(), done }
        : { kind: "discovery" as AiMemoryKind, text: rest, done };
    });
}

function EditDialog({ memory, onClose }: { memory: AiMemory | "new"; onClose: () => void }) {
  const t = useT();
  const { projects, toast } = useApp();
  const isNew = memory === "new";
  const [title, setTitle] = useState(isNew ? "" : memory.title);
  const [summary, setSummary] = useState(isNew ? "" : memory.summary);
  const [items, setItems] = useState(isNew ? "" : itemsToText(memory.items));
  const [projectId, setProjectId] = useState(isNew ? (projects[0]?.id ?? "") : (memory.projectId ?? ""));
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      if (isNew) {
        await api.aiMemoryNote({ projectId, title, summary, pinned: true });
      } else {
        await api.aiMemoryUpdate(memory.id, { title, summary, items: textToItems(items) });
      }
      onClose();
    } catch (e) {
      toast({ kind: "error", title: t("pages.memory.notSaved"), body: errorMessage(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={isNew ? t("pages.memory.newNote") : t("pages.memory.editMemory")}
      width="max-w-2xl"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>{t("pages.memory.cancel")}</Button>
          <Button variant="primary" loading={busy} disabled={!title.trim() || !summary.trim() || (isNew && !projectId)} onClick={save}>{t("pages.memory.save")}</Button>
        </>
      }
    >
      <div className="space-y-3">
        {isNew && (
          <label className="block text-xs text-fg-muted">
            {t("pages.memory.project")}
            <Select className="mt-1 w-full" value={projectId} onChange={(e) => setProjectId(e.target.value)}>
              {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </Select>
          </label>
        )}
        <label className="block text-xs text-fg-muted">
          {t("pages.memory.fieldTitle")}
          <Input className="mt-1" value={title} maxLength={120} onChange={(e) => setTitle(e.target.value)} />
        </label>
        <label className="block text-xs text-fg-muted">
          {isNew ? t("pages.memory.whatRemember") : t("pages.memory.summary")}
          <Textarea className="mt-1" rows={4} value={summary} onChange={(e) => setSummary(e.target.value)} />
        </label>
        {!isNew && (
          <label className="block text-xs text-fg-muted">
            {t("pages.memory.itemsA")}<code>kind: text</code>{t("pages.memory.itemsB")}<code>[x]</code>{t("pages.memory.itemsC")}
            <Textarea className="mt-1 font-mono text-xs" rows={8} value={items} onChange={(e) => setItems(e.target.value)} />
          </label>
        )}
        {isNew && <p className="text-[11px] text-fg-subtle">{t("pages.memory.pinnedNote")}</p>}
      </div>
    </Dialog>
  );
}

function MemoryCard({ m, onEdit, onDelete }: { m: AiMemory; onEdit: () => void; onDelete: () => void }) {
  const t = useT();
  const toast = useApp((s) => s.toast);
  return (
    <Card className="p-4">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            {m.pinned && <Pin className="size-3.5 shrink-0 text-accent" aria-label={t("pages.memory.pinned")} />}
            <h3 className="truncate text-[13px] font-semibold">{m.title}</h3>
          </div>
          <div className="mt-0.5 text-[11px] text-fg-subtle">
            {m.projectName ?? m.cwd} · {new Date(m.updatedAt).toLocaleString(dateLocale())} ·{" "}
            {m.source === "ai" ? t("pages.memory.aiSummary", { model: m.model ?? "", session: m.sessionName ?? "" }) : t("pages.memory.yourNote")}
          </div>
        </div>
        <div className="flex shrink-0 items-center">
          <IconButton label={m.pinned ? t("pages.memory.unpin") : t("pages.memory.pin")} onClick={() => void api.aiMemoryUpdate(m.id, { pinned: !m.pinned })}>
            {m.pinned ? <PinOff /> : <Pin />}
          </IconButton>
          <IconButton
            label={t("pages.memory.copyMd")}
            onClick={async () => {
              await copyText(await api.aiMemoryMarkdown(m.id));
              toast({ kind: "success", title: t("pages.memory.copiedMd") });
            }}
          >
            <Copy />
          </IconButton>
          <IconButton label={t("pages.memory.edit")} onClick={onEdit}><Pencil /></IconButton>
          <IconButton label={t("pages.memory.delete")} onClick={onDelete}><Trash2 /></IconButton>
        </div>
      </div>
      <p className="selectable mt-2 whitespace-pre-wrap text-xs text-fg-muted">{m.summary}</p>
      {m.items.length > 0 && (
        <ul className="mt-2 space-y-1">
          {m.items.map((it, i) => (
            <li key={i} className={cn("selectable flex gap-2 text-xs", it.kind === "task" && it.done && "text-fg-subtle line-through")}>
              <span className="w-[72px] shrink-0 text-[10px] uppercase tracking-wider text-fg-subtle">{KIND_KEY[it.kind] ? t(KIND_KEY[it.kind]) : it.kind}</span>
              <span>{it.text}</span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export function MemoryPage() {
  const t = useT();
  const { projects, toast } = useApp();
  const [status, setStatus] = useState<AiMemoryStatus | null>(null);
  const [items, setItems] = useState<AiMemory[] | null>(null);
  const [query, setQuery] = useState("");
  const [projectId, setProjectId] = useState("");
  const [editing, setEditing] = useState<AiMemory | "new" | null>(null);
  const [deleting, setDeleting] = useState<AiMemory | null>(null);
  const [consent, setConsent] = useState(false);
  const [progress, setProgress] = useState<BackfillProgress | null>(null);

  const load = useCallback(() => {
    void api.aiMemoryStatus().then(setStatus).catch(() => {});
    void api
      .aiMemoriesList({ query: query.trim() || undefined, projectId: projectId || undefined })
      .then(setItems)
      .catch((e) => toast({ kind: "error", title: tr("pages.memory.loadFailed"), body: errorMessage(e) }));
  }, [query, projectId, toast]);

  useEffect(() => {
    const t = window.setTimeout(load, 150);
    return () => window.clearTimeout(t);
  }, [load]);
  useEffect(() => {
    const a = onMemoryUpdated(load);
    const b = onMemoryBackfill(setProgress);
    return () => {
      void a.then((f) => f());
      void b.then((f) => f());
    };
  }, [load]);

  return (
    <div className="h-full overflow-y-auto">
      <PageHeader
        title={t("pages.memory.title")}
        subtitle={t("pages.memory.subtitle")}
        actions={
          <div className="flex gap-2">
            {status?.enabled && status.pendingBackfill > 0 && (
              <Button
                variant="secondary"
                disabled={progress != null && !progress.finished}
                onClick={async () => {
                  try {
                    const n = await api.aiMemoryBackfill(projectId || undefined, 20);
                    setProgress({ done: 0, total: n, failed: 0, finished: n === 0, stoppedReason: null });
                  } catch (e) {
                    toast({ kind: "error", title: t("pages.memory.backfillFailed"), body: errorMessage(e) });
                  }
                }}
              >
                <History /> {t("pages.memory.summarizePast", { n: Math.min(20, status.pendingBackfill) })}
              </Button>
            )}
            <Button variant="primary" disabled={projects.length === 0} onClick={() => setEditing("new")}>
              <Plus /> {t("pages.memory.newNoteBtn")}
            </Button>
          </div>
        }
      />
      <div className="space-y-4 px-8 py-6">
        {status && !status.enabled && (
          <Card className="flex items-start gap-3 p-4">
            <Brain className="mt-0.5 size-5 shrink-0 text-accent" />
            <div className="flex-1 text-xs text-fg-muted">
              <div className="text-[13px] font-medium text-fg">{t("pages.memory.aiOff")}</div>
              {t("pages.memory.aiOffBody")}
            </div>
            <Button size="sm" variant="primary" onClick={() => setConsent(true)}>{t("pages.memory.turnOn")}</Button>
          </Card>
        )}
        {progress && (
          <div className="rounded-md border border-border bg-panel px-3 py-2 text-xs text-fg-muted" role="status">
            {t("pages.memory.progress", { done: progress.done, total: progress.total, failed: progress.failed, finished: progress.finished ? 1 : 0, reason: progress.stoppedReason ?? "" })}
          </div>
        )}
        <div className="flex gap-2">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-fg-subtle" />
            <Input className="pl-8" placeholder={t("pages.memory.searchPlaceholder")} value={query} onChange={(e) => setQuery(e.target.value)} aria-label={t("pages.memory.searchLabel")} />
          </div>
          <Select className="w-52" value={projectId} onChange={(e) => setProjectId(e.target.value)} aria-label={t("pages.memory.project")}>
            <option value="">{t("pages.memory.allProjects")}</option>
            {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
          </Select>
        </div>
        {!items ? (
          <div className="flex justify-center py-10"><Spinner /></div>
        ) : items.length === 0 ? (
          <Card>
            <EmptyState
              icon={<Brain />}
              title={query ? t("pages.memory.nothingMatches") : t("pages.memory.noMemory")}
              body={query ? t("pages.memory.tryOther") : status?.enabled ? t("pages.memory.appearWhenEnd") : t("pages.memory.writeOrEnable")}
            />
          </Card>
        ) : (
          <div className="space-y-3">
            {items.map((m) => (
              <MemoryCard key={m.id} m={m} onEdit={() => setEditing(m)} onDelete={() => setDeleting(m)} />
            ))}
          </div>
        )}
      </div>
      {editing && <EditDialog memory={editing} onClose={() => { setEditing(null); load(); }} />}
      <ConfirmDialog
        open={deleting != null}
        onOpenChange={(o) => !o && setDeleting(null)}
        title={t("pages.memory.deleteTitle")}
        danger
        confirmLabel={t("pages.memory.delete")}
        body={t("pages.memory.deleteBody")}
        onConfirm={async () => {
          if (deleting) await api.aiMemoryDelete(deleting.id);
          setDeleting(null);
          load();
        }}
      />
      <MemoryConsentDialog open={consent} onOpenChange={setConsent} onEnabled={(s) => { setStatus(s); load(); }} />
    </div>
  );
}

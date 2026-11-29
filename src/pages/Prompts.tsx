import { copyText } from "../lib/clipboard";
import { BookText, Copy, ListPlus, Plus, Search, Star, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Card, ConfirmDialog, Dialog, EmptyState, IconButton, Input, Label, PageHeader, Select, Textarea } from "../components/ui";
import { tr, useT } from "../i18n";
import { api, errorMessage } from "../lib/api";
import type { PromptTemplate } from "../lib/types";
import { cn, fillTemplate, templateVariables } from "../lib/utils";
import { useApp } from "../stores/app";

type Draft = Partial<PromptTemplate> & { tagsText?: string };

function UseDialog({ prompt, onClose }: { prompt: PromptTemplate; onClose: () => void }) {
  const t = useT();
  const { sessions, toast, projects } = useApp();
  const vars = templateVariables(prompt.body);
  const [values, setValues] = useState<Record<string, string>>({});
  const live = Object.values(sessions).filter((s) => s.live);
  const [target, setTarget] = useState(live[0]?.id ?? "");
  const session = sessions[target];
  const project = projects.find((p) => p.id === session?.projectId);
  const auto: Record<string, string> = { project: project?.name ?? "", cwd: session?.cwd ?? "" };
  const text = fillTemplate(prompt.body, { ...auto, ...Object.fromEntries(Object.entries(values).filter(([, v]) => v)) });
  return (
    <Dialog
      open
      onOpenChange={(o) => !o && onClose()}
      title={t("pages.prompts.useTitle", { title: prompt.title })}
      description={t("pages.prompts.useDesc")}
      width="max-w-2xl"
      footer={
        <>
          <Button variant="ghost" onClick={async () => { await copyText(text); toast({ kind: "success", title: t("pages.prompts.copied") }); onClose(); }}>
            <Copy /> {t("pages.prompts.copy")}
          </Button>
          <Button
            variant="primary"
            disabled={!target}
            onClick={async () => {
              try {
                await api.queueAdd(target, text);
                toast({ kind: "success", title: t("pages.prompts.queued"), body: t("pages.prompts.queuedBody") });
                onClose();
              } catch (e) {
                toast({ kind: "error", title: t("pages.prompts.notQueued"), body: errorMessage(e) });
              }
            }}
          >
            <ListPlus /> {t("pages.prompts.addToQueue")}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div>
          <Label>{t("pages.prompts.targetSession")}</Label>
          <Select value={target} onChange={(e) => setTarget(e.target.value)}>
            {live.length === 0 && <option value="">{t("pages.prompts.noRunning")}</option>}
            {live.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
          </Select>
        </div>
        {vars.map((v) => (
          <div key={v}>
            <Label hint={v in auto ? t("pages.prompts.autoFilled") : undefined}>{`{{${v}}}`}</Label>
            <Input value={values[v] ?? ""} placeholder={auto[v] || ""} onChange={(e) => setValues({ ...values, [v]: e.target.value })} />
          </div>
        ))}
        <div>
          <Label>{t("pages.prompts.preview")}</Label>
          <pre className="selectable max-h-60 overflow-y-auto whitespace-pre-wrap rounded-md border border-border bg-bg-subtle p-3 text-xs">{text}</pre>
        </div>
      </div>
    </Dialog>
  );
}

export function PromptsPage() {
  const t = useT();
  const { toast, projects } = useApp();
  const [items, setItems] = useState<PromptTemplate[]>([]);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("");
  const [favOnly, setFavOnly] = useState(false);
  const [edit, setEdit] = useState<Draft | null>(null);
  const [use, setUse] = useState<PromptTemplate | null>(null);
  const [del, setDel] = useState<PromptTemplate | null>(null);
  const load = useCallback(() => api.promptsList().then(setItems, (e) => toast({ kind: "error", title: tr("pages.prompts.loadFailed"), body: errorMessage(e) })), [toast]);
  useEffect(() => void load(), [load]);

  const categories = useMemo(() => [...new Set(items.map((i) => i.category))].sort(), [items]);
  const q = query.trim().toLowerCase();
  const list = items.filter(
    (i) =>
      (!category || i.category === category) &&
      (!favOnly || i.favorite) &&
      (!q || i.title.toLowerCase().includes(q) || i.body.toLowerCase().includes(q) || i.tags.some((t) => t.includes(q))),
  );

  const save = async () => {
    if (!edit) return;
    try {
      await api.promptSave({
        id: edit.id,
        title: edit.title ?? "",
        body: edit.body ?? "",
        category: edit.category,
        favorite: edit.favorite,
        projectId: edit.projectId || null,
        tags: (edit.tagsText ?? "").split(",").map((t) => t.trim()).filter(Boolean),
      });
      setEdit(null);
      void load();
    } catch (e) {
      toast({ kind: "error", title: t("pages.prompts.notSaved"), body: errorMessage(e) });
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={t("pages.prompts.title")}
        subtitle={t("pages.prompts.subtitle")}
        actions={<Button variant="primary" onClick={() => setEdit({ category: "General", tagsText: "" })}><Plus /> {t("pages.prompts.new")}</Button>}
      />
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-8 py-3">
        <div className="relative w-72">
          <Search className="absolute left-2.5 top-2 size-4 text-fg-subtle" />
          <Input className="pl-8" placeholder={t("pages.prompts.search")} value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        <Select className="w-44" value={category} onChange={(e) => setCategory(e.target.value)} aria-label={t("pages.prompts.category")}>
          <option value="">{t("pages.prompts.allCategories")}</option>
          {categories.map((c) => <option key={c}>{c}</option>)}
        </Select>
        <Button size="sm" variant={favOnly ? "secondary" : "ghost"} onClick={() => setFavOnly((v) => !v)}>
          <Star className={cn(favOnly && "fill-warning text-warning")} /> {t("pages.prompts.favorites")}
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-5">
        {list.length === 0 ? (
          <Card>
            <EmptyState icon={<BookText />} title={items.length ? t("pages.prompts.noMatch") : t("pages.prompts.emptyLibrary")} body={t("pages.prompts.emptyBody")} action={!items.length && <Button variant="primary" onClick={() => setEdit({ category: "General", tagsText: "" })}><Plus /> {t("pages.prompts.new")}</Button>} />
          </Card>
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {list.map((p) => (
              <Card key={p.id} className="flex flex-col p-3.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{p.category}{p.projectId && ` · ${projects.find((x) => x.id === p.projectId)?.name ?? t("pages.prompts.projectFallback")}`}</div>
                    <div className="truncate text-[13px] font-medium">{p.title}</div>
                  </div>
                  <IconButton
                    label={p.favorite ? t("pages.prompts.unfavorite") : t("pages.prompts.favorite")}
                    onClick={async () => {
                      await api.promptSave({ ...p, favorite: !p.favorite });
                      void load();
                    }}
                  >
                    <Star className={cn(p.favorite && "fill-warning text-warning")} />
                  </IconButton>
                </div>
                <div className="selectable mt-1.5 line-clamp-4 flex-1 whitespace-pre-wrap text-xs text-fg-muted">{p.body}</div>
                {p.tags.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1">
                    {p.tags.map((t) => <span key={t} className="rounded bg-panel-2 px-1.5 py-0.5 text-[10px] text-fg-muted">#{t}</span>)}
                  </div>
                )}
                <div className="mt-3 flex gap-1 border-t border-border pt-2.5">
                  <Button size="sm" onClick={() => setUse(p)}>{t("pages.prompts.use")}</Button>
                  <Button size="sm" variant="ghost" onClick={() => setEdit({ ...p, tagsText: p.tags.join(", ") })}>{t("pages.prompts.edit")}</Button>
                  <IconButton label={t("pages.prompts.delete")} className="ml-auto" onClick={() => setDel(p)}><Trash2 /></IconButton>
                </div>
              </Card>
            ))}
          </div>
        )}
      </div>
      {edit && (
        <Dialog
          open
          onOpenChange={(o) => !o && setEdit(null)}
          title={edit.id ? t("pages.prompts.editTitle") : t("pages.prompts.new")}
          width="max-w-2xl"
          footer={<><Button variant="ghost" onClick={() => setEdit(null)}>{t("pages.prompts.cancel")}</Button><Button variant="primary" disabled={!edit.title?.trim() || !edit.body?.trim()} onClick={save}>{t("pages.prompts.save")}</Button></>}
        >
          <div className="space-y-3">
            <div><Label>{t("pages.prompts.fieldTitle")}</Label><Input value={edit.title ?? ""} maxLength={200} onChange={(e) => setEdit({ ...edit, title: e.target.value })} /></div>
            <div className="grid grid-cols-2 gap-3">
              <div><Label>{t("pages.prompts.fieldCategory")}</Label><Input value={edit.category ?? ""} list="prompt-categories" onChange={(e) => setEdit({ ...edit, category: e.target.value })} /><datalist id="prompt-categories">{categories.map((c) => <option key={c} value={c} />)}</datalist></div>
              <div>
                <Label>{t("pages.prompts.projectTemplate")}</Label>
                <Select value={edit.projectId ?? ""} onChange={(e) => setEdit({ ...edit, projectId: e.target.value || null })}>
                  <option value="">{t("pages.prompts.allProjects")}</option>
                  {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </Select>
              </div>
            </div>
            <div><Label hint={t("pages.prompts.tagsHint")}>{t("pages.prompts.tags")}</Label><Input value={edit.tagsText ?? ""} onChange={(e) => setEdit({ ...edit, tagsText: e.target.value })} /></div>
            <div>
              <Label hint={t("pages.prompts.promptHint")}>{t("pages.prompts.fieldPrompt")}</Label>
              <Textarea rows={10} className="font-mono text-xs" value={edit.body ?? ""} onChange={(e) => setEdit({ ...edit, body: e.target.value })} />
            </div>
          </div>
        </Dialog>
      )}
      {use && <UseDialog prompt={use} onClose={() => setUse(null)} />}
      <ConfirmDialog open={!!del} onOpenChange={(o) => !o && setDel(null)} title={t("pages.prompts.deleteTitle")} danger confirmLabel={t("pages.prompts.delete")} body={t("pages.prompts.deleteBody", { title: del?.title ?? "" })} onConfirm={async () => { await api.promptDelete(del!.id); void load(); }} />
    </div>
  );
}

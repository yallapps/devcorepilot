import { copyText } from "../lib/clipboard";
import { BookText, Copy, ListPlus, Plus, Search, Star, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { Button, Card, ConfirmDialog, Dialog, EmptyState, IconButton, Input, Label, PageHeader, Select, Textarea } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import type { PromptTemplate } from "../lib/types";
import { cn, fillTemplate, templateVariables } from "../lib/utils";
import { useApp } from "../stores/app";

type Draft = Partial<PromptTemplate> & { tagsText?: string };

function UseDialog({ prompt, onClose }: { prompt: PromptTemplate; onClose: () => void }) {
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
      title={`Use “${prompt.title}”`}
      description="Fill the variables, then copy the prompt or add it to a session's queue."
      width="max-w-2xl"
      footer={
        <>
          <Button variant="ghost" onClick={async () => { await copyText(text); toast({ kind: "success", title: "Prompt copied" }); onClose(); }}>
            <Copy /> Copy
          </Button>
          <Button
            variant="primary"
            disabled={!target}
            onClick={async () => {
              try {
                await api.queueAdd(target, text);
                toast({ kind: "success", title: "Added to the session queue", body: "Open the queue in the workspace panel to send it." });
                onClose();
              } catch (e) {
                toast({ kind: "error", title: "Not queued", body: errorMessage(e) });
              }
            }}
          >
            <ListPlus /> Add to queue
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div>
          <Label>Target session</Label>
          <Select value={target} onChange={(e) => setTarget(e.target.value)}>
            {live.length === 0 && <option value="">No running session</option>}
            {live.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
          </Select>
        </div>
        {vars.map((v) => (
          <div key={v}>
            <Label hint={v in auto ? "auto-filled" : undefined}>{`{{${v}}}`}</Label>
            <Input value={values[v] ?? ""} placeholder={auto[v] || ""} onChange={(e) => setValues({ ...values, [v]: e.target.value })} />
          </div>
        ))}
        <div>
          <Label>Preview</Label>
          <pre className="selectable max-h-60 overflow-y-auto whitespace-pre-wrap rounded-md border border-border bg-bg-subtle p-3 text-xs">{text}</pre>
        </div>
      </div>
    </Dialog>
  );
}

export function PromptsPage() {
  const { toast, projects } = useApp();
  const [items, setItems] = useState<PromptTemplate[]>([]);
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("");
  const [favOnly, setFavOnly] = useState(false);
  const [edit, setEdit] = useState<Draft | null>(null);
  const [use, setUse] = useState<PromptTemplate | null>(null);
  const [del, setDel] = useState<PromptTemplate | null>(null);
  const load = useCallback(() => api.promptsList().then(setItems, (e) => toast({ kind: "error", title: "Cannot load prompts", body: errorMessage(e) })), [toast]);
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
      toast({ kind: "error", title: "Prompt not saved", body: errorMessage(e) });
    }
  };

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title="Prompt Library"
        subtitle="Reusable prompts with {{variables}}, categories and tags. Stored locally."
        actions={<Button variant="primary" onClick={() => setEdit({ category: "General", tagsText: "" })}><Plus /> New prompt</Button>}
      />
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-8 py-3">
        <div className="relative w-72">
          <Search className="absolute left-2.5 top-2 size-4 text-fg-subtle" />
          <Input className="pl-8" placeholder="Search prompts and tags…" value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        <Select className="w-44" value={category} onChange={(e) => setCategory(e.target.value)} aria-label="Category">
          <option value="">All categories</option>
          {categories.map((c) => <option key={c}>{c}</option>)}
        </Select>
        <Button size="sm" variant={favOnly ? "secondary" : "ghost"} onClick={() => setFavOnly((v) => !v)}>
          <Star className={cn(favOnly && "fill-warning text-warning")} /> Favorites
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-5">
        {list.length === 0 ? (
          <Card>
            <EmptyState icon={<BookText />} title={items.length ? "No prompts match" : "Your prompt library is empty"} body="Save prompts you use often, e.g. “Review {{file}} for security issues”." action={!items.length && <Button variant="primary" onClick={() => setEdit({ category: "General", tagsText: "" })}><Plus /> New prompt</Button>} />
          </Card>
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {list.map((p) => (
              <Card key={p.id} className="flex flex-col p-3.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{p.category}{p.projectId && ` · ${projects.find((x) => x.id === p.projectId)?.name ?? "project"}`}</div>
                    <div className="truncate text-[13px] font-medium">{p.title}</div>
                  </div>
                  <IconButton
                    label={p.favorite ? "Remove from favorites" : "Add to favorites"}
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
                  <Button size="sm" onClick={() => setUse(p)}>Use</Button>
                  <Button size="sm" variant="ghost" onClick={() => setEdit({ ...p, tagsText: p.tags.join(", ") })}>Edit</Button>
                  <IconButton label="Delete" className="ml-auto" onClick={() => setDel(p)}><Trash2 /></IconButton>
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
          title={edit.id ? "Edit prompt" : "New prompt"}
          width="max-w-2xl"
          footer={<><Button variant="ghost" onClick={() => setEdit(null)}>Cancel</Button><Button variant="primary" disabled={!edit.title?.trim() || !edit.body?.trim()} onClick={save}>Save</Button></>}
        >
          <div className="space-y-3">
            <div><Label>Title</Label><Input value={edit.title ?? ""} maxLength={200} onChange={(e) => setEdit({ ...edit, title: e.target.value })} /></div>
            <div className="grid grid-cols-2 gap-3">
              <div><Label>Category</Label><Input value={edit.category ?? ""} list="prompt-categories" onChange={(e) => setEdit({ ...edit, category: e.target.value })} /><datalist id="prompt-categories">{categories.map((c) => <option key={c} value={c} />)}</datalist></div>
              <div>
                <Label>Project template</Label>
                <Select value={edit.projectId ?? ""} onChange={(e) => setEdit({ ...edit, projectId: e.target.value || null })}>
                  <option value="">All projects</option>
                  {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </Select>
              </div>
            </div>
            <div><Label hint="comma-separated">Tags</Label><Input value={edit.tagsText ?? ""} onChange={(e) => setEdit({ ...edit, tagsText: e.target.value })} /></div>
            <div>
              <Label hint="{{project}} and {{cwd}} are filled automatically">Prompt</Label>
              <Textarea rows={10} className="font-mono text-xs" value={edit.body ?? ""} onChange={(e) => setEdit({ ...edit, body: e.target.value })} />
            </div>
          </div>
        </Dialog>
      )}
      {use && <UseDialog prompt={use} onClose={() => setUse(null)} />}
      <ConfirmDialog open={!!del} onOpenChange={(o) => !o && setDel(null)} title="Delete prompt?" danger confirmLabel="Delete" body={`“${del?.title}” will be permanently removed.`} onConfirm={async () => { await api.promptDelete(del!.id); void load(); }} />
    </div>
  );
}

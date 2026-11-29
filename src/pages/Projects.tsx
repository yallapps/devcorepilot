import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderGit2, FolderPlus, Plus } from "lucide-react";
import { Button, Card, EmptyState, PageHeader } from "../components/ui";
import { api, errorMessage } from "../lib/api";
import { tr, useT } from "../i18n";
import { relativeTime } from "../lib/utils";
import { useApp } from "../stores/app";

export async function pickAndAddProject(): Promise<string | null> {
  const { upsertProject, toast } = useApp.getState();
  const dir = await openDialog({ directory: true, multiple: false, title: tr("pages.projects.pickTitle") });
  if (typeof dir !== "string") return null;
  try {
    const p = await api.projectAdd(dir);
    upsertProject(p);
    toast({ kind: "success", title: tr("pages.projects.added", { name: p.name }) });
    return p.id;
  } catch (e) {
    toast({ kind: "error", title: tr("pages.projects.addFailed"), body: errorMessage(e) });
    return null;
  }
}

export function ProjectsPage() {
  const t = useT();
  const { projects, sessions, navigate, openNewSession } = useApp();
  return (
    <div className="h-full overflow-y-auto">
      <PageHeader
        title={t("pages.projects.title")}
        subtitle={t("pages.projects.subtitle")}
        actions={
          <Button variant="primary" onClick={() => void pickAndAddProject()}>
            <FolderPlus /> {t("pages.projects.add")}
          </Button>
        }
      />
      <div className="px-8 py-6">
        {projects.length === 0 ? (
          <Card>
            <EmptyState
              icon={<FolderGit2 />}
              title={t("pages.projects.empty")}
              body={t("pages.projects.emptyBody")}
              action={<Button variant="primary" onClick={() => void pickAndAddProject()}><FolderPlus /> {t("pages.projects.add")}</Button>}
            />
          </Card>
        ) : (
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {projects.map((p) => {
              const ps = Object.values(sessions).filter((s) => s.projectId === p.id);
              const running = ps.filter((s) => s.live).length;
              return (
                <Card key={p.id} className="group flex flex-col p-4 transition-colors hover:border-border-strong">
                  <button className="flex-1 text-left" onClick={() => navigate({ name: "project", id: p.id })}>
                    <div className="flex items-center gap-2">
                      <FolderGit2 className="size-4 text-fg-subtle" />
                      <span className="truncate text-[14px] font-semibold">{p.name}</span>
                    </div>
                    <div className="mt-1 truncate text-[11px] text-fg-subtle" title={p.path}>{p.path}</div>
                    <div className="mt-3 flex gap-4 text-[11px] text-fg-muted">
                      <span>{t("common.sessions", { n: ps.length })}</span>
                      {running > 0 && <span className="text-success">{t("pages.projects.running", { n: running })}</span>}
                      <span className="ml-auto text-fg-subtle">{relativeTime(p.lastOpenedAt ?? p.createdAt)}</span>
                    </div>
                  </button>
                  <div className="mt-3 flex gap-2 border-t border-border pt-3">
                    <Button size="sm" onClick={() => openNewSession({ projectId: p.id })}>
                      <Plus /> {t("pages.projects.sessionBtn")}
                    </Button>
                    <Button size="sm" variant="ghost" onClick={() => navigate({ name: "project", id: p.id })}>
                      {t("common.open")}
                    </Button>
                  </div>
                </Card>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

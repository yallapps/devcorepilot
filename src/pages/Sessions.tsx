import { ChevronDown, ChevronRight, Pencil, Plus, Search, Send, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { ExternalSessions } from "../components/sessions/ExternalSessions";
import { SessionRow } from "../components/sessions/SessionCard";
import { BroadcastDialog, flattenGroups } from "../components/sessions/OrganizeDialogs";
import { Button, Card, Dialog, EmptyState, IconButton, Input, PageHeader, Select } from "../components/ui";
import { useT } from "../i18n";
import { api, errorMessage } from "../lib/api";
import type { ProviderId, Session, SessionGroup, SessionStatus } from "../lib/types";
import { AGENTS, providerMeta, SESSION_COLORS } from "../lib/utils";
import { useApp } from "../stores/app";
import { modeOf } from "../lib/mode";

type StatusFilter = "all" | "live" | "needs_input" | "resumable" | "failed" | "archived";

export function SessionList({ provider, projectId, title }: { provider?: ProviderId; projectId?: string; title?: string }) {
  const tt = useT();
  const { sessions, projects, openNewSession } = useApp();
  const [query, setQuery] = useState("");
  // Claude mode: the history starts on Claude Code (the filter can still show the others).
  const claudeMode = useApp((s) => modeOf(s.settings) === "claude");
  const [prov, setProv] = useState<ProviderId | "">(provider ?? (claudeMode ? "claude-code" : ""));
  const [proj, setProj] = useState(projectId ?? "");
  const [status, setStatus] = useState<StatusFilter>("all");
  const [results, setResults] = useState<Session[] | null>(null);

  useEffect(() => setProv(provider ?? (claudeMode ? "claude-code" : "")), [provider, claudeMode]);

  // Text search is executed in SQLite (name, directory, last message, project, provider id).
  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setResults(null);
      return;
    }
    const t = setTimeout(() => {
      const statuses: SessionStatus[] | undefined = status === "failed" ? ["failed"] : undefined;
      api
        .sessionsList({ query: q, provider: prov || undefined, projectId: proj || undefined, statuses, includeArchived: status === "archived", limit: 500 })
        .then(setResults, () => setResults([]));
    }, 180);
    return () => clearTimeout(t);
  }, [query, prov, proj, status]);

  const source = results ? results.map((r) => sessions[r.id] ?? r) : Object.values(sessions);
  const list = source
    .filter((s) => (prov ? s.provider === prov : true))
    .filter((s) => (proj ? s.projectId === proj : true))
    .filter((s) => {
      switch (status) {
        case "live": return s.live && !s.archived;
        case "needs_input": return s.live && s.status === "waiting_for_input";
        case "resumable": return !s.live && !!s.providerSessionId && !s.archived;
        case "failed": return s.status === "failed" && !s.archived;
        case "archived": return s.archived;
        default: return !s.archived;
      }
    })
    .sort(
      (a, b) =>
        Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) ||
        (b.lastActivityAt ?? b.createdAt).localeCompare(a.lastActivityAt ?? a.createdAt),
    );
  const [byGroup, setByGroup] = useState(false);
  const [broadcast, setBroadcast] = useState(false);

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={title ?? (provider ? tt("pages.sessions.providerSessions", { provider: providerMeta[provider].label }) : tt("pages.sessions.allSessions"))}
        subtitle={tt("common.sessions", { n: list.length })}
        actions={
          <Button variant="primary" onClick={() => openNewSession({ provider, projectId })}>
            <Plus /> {tt("pages.sessions.newSession")}
          </Button>
        }
      />
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-8 py-3">
        <div className="relative w-72">
          <Search className="absolute left-2.5 top-2 size-4 text-fg-subtle" />
          <Input className="pl-8" placeholder={tt("pages.sessions.searchPlaceholder")} value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        {!provider && (
          <Select className="w-40" value={prov} onChange={(e) => setProv(e.target.value as ProviderId | "")} aria-label={tt("pages.sessions.provider")}>
            <option value="">{tt("pages.sessions.allAgents")}</option>
            {AGENTS.map((p) => <option key={p} value={p}>{providerMeta[p].label}</option>)}
            <option value="shell">{tt("pages.sessions.terminals")}</option>
          </Select>
        )}
        {!projectId && (
          <Select className="w-48" value={proj} onChange={(e) => setProj(e.target.value)} aria-label={tt("pages.sessions.project")}>
            <option value="">{tt("pages.sessions.allProjects")}</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>{p.name}</option>
            ))}
          </Select>
        )}
        <Select className="w-48" value={status} onChange={(e) => setStatus(e.target.value as StatusFilter)} aria-label={tt("pages.sessions.status")}>
          <option value="all">{tt("pages.sessions.anyStatus")}</option>
          <option value="live">{tt("pages.sessions.running")}</option>
          <option value="needs_input">{tt("status.waiting_for_input")}</option>
          <option value="resumable">{tt("pages.sessions.resumable")}</option>
          <option value="failed">{tt("status.failed")}</option>
          <option value="archived">{tt("pages.sessions.archived")}</option>
        </Select>
        <label className="flex items-center gap-1.5 text-xs text-fg-muted">
          <input type="checkbox" checked={byGroup} onChange={(e) => setByGroup(e.target.checked)} aria-label={tt("pages.sessions.groupByGroup")} /> {tt("pages.sessions.byGroup")}
        </label>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={() => setBroadcast(true)} disabled={!Object.values(sessions).some((s) => s.live)}>
          <Send /> {tt("pages.sessions.broadcast")}
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-4">
        {list.length === 0 ? (
          <Card>
            <EmptyState title={tt("pages.sessions.noMatch")} body={query ? tt("pages.sessions.tryOther") : tt("pages.sessions.willAppear")} />
          </Card>
        ) : byGroup ? (
          <GroupedSessions sessions={list} showProject={!projectId} />
        ) : (
          <Card className="overflow-hidden">
            {list.map((s) => <SessionRow key={s.id} session={s} showProject={!projectId} />)}
          </Card>
        )}
        <BroadcastDialog open={broadcast} onOpenChange={setBroadcast} />
        {!projectId && <ExternalSessions provider={provider} />}
      </div>
    </div>
  );
}

/** Sessions under their group and sub-groups (collapsible), then the ungrouped ones. */
function GroupedSessions({ sessions, showProject }: { sessions: Session[]; showProject: boolean }) {
  const tt = useT();
  const toast = useApp((s) => s.toast);
  const [groups, setGroups] = useState<SessionGroup[]>([]);
  const [closed, setClosed] = useState<Set<string>>(new Set());
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const load = () => api.groupsList().then(setGroups, () => {});
  useEffect(() => void load(), [sessions.length]);
  const flat = flattenGroups(groups);
  const known = new Set(groups.map((g) => g.id));
  const ungrouped = sessions.filter((s) => !s.groupId || !known.has(s.groupId));
  const hidden = (g: SessionGroup): boolean => {
    let p = g.parentId;
    while (p) {
      if (closed.has(p)) return true;
      p = groups.find((x) => x.id === p)?.parentId ?? null;
    }
    return false;
  };
  return (
    <div className="space-y-3">
      <Dialog
        open={renaming != null}
        onOpenChange={(o) => !o && setRenaming(null)}
        title={tt("pages.sessions.renameGroup")}
        footer={
          <Button
            variant="primary"
            disabled={!renaming?.name.trim()}
            onClick={async () => {
              if (!renaming) return;
              await api.groupUpdate(renaming.id, { name: renaming.name }).catch((e) => toast({ kind: "error", title: tt("pages.sessions.notRenamed"), body: errorMessage(e) }));
              setRenaming(null);
              void load();
            }}
          >
            {tt("pages.sessions.rename")}
          </Button>
        }
      >
        <Input autoFocus value={renaming?.name ?? ""} maxLength={100} onChange={(e) => setRenaming((r) => (r ? { ...r, name: e.target.value } : r))} aria-label={tt("pages.sessions.groupName")} />
      </Dialog>
      {flat.filter(({ group }) => !hidden(group)).map(({ group, depth }) => {
        const own = sessions.filter((s) => s.groupId === group.id);
        const isClosed = closed.has(group.id);
        return (
          <div key={group.id} style={{ marginLeft: depth * 16 }}>
            <div className="group mb-1 flex items-center gap-2 text-[13px] font-medium">
              <button
                className="flex items-center gap-1.5"
                aria-expanded={!isClosed}
                onClick={() => setClosed((c) => { const n = new Set(c); if (n.has(group.id)) n.delete(group.id); else n.add(group.id); return n; })}
              >
                {isClosed ? <ChevronRight className="size-4" /> : <ChevronDown className="size-4" />}
                {group.color && <span className="size-2 rounded-full" style={{ background: SESSION_COLORS[group.color] }} />}
                {group.name}
              </button>
              <span className="text-[11px] text-fg-subtle">{own.length}</span>
              <span className="ml-auto flex gap-0.5 opacity-0 group-hover:opacity-100">
                <IconButton
                  label={tt("pages.sessions.renameGroup")}
                  onClick={() => setRenaming({ id: group.id, name: group.name })}
                >
                  <Pencil />
                </IconButton>
                <IconButton
                  label={tt("pages.sessions.deleteGroup")}
                  onClick={async () => {
                    await api.groupDelete(group.id);
                    void load();
                  }}
                >
                  <Trash2 />
                </IconButton>
              </span>
            </div>
            {!isClosed && own.length > 0 && (
              <Card className="overflow-hidden">
                {own.map((s) => <SessionRow key={s.id} session={s} showProject={showProject} />)}
              </Card>
            )}
          </div>
        );
      })}
      {ungrouped.length > 0 && (
        <div>
          <div className="mb-1 text-[13px] font-medium text-fg-muted">{tt("pages.sessions.noGroup")} <span className="text-[11px] text-fg-subtle">{ungrouped.length}</span></div>
          <Card className="overflow-hidden">
            {ungrouped.map((s) => <SessionRow key={s.id} session={s} showProject={showProject} />)}
          </Card>
        </div>
      )}
    </div>
  );
}

export function SessionsPage({ provider }: { provider?: ProviderId }) {
  return <SessionList provider={provider} />;
}

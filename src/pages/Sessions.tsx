import { Plus, Search } from "lucide-react";
import { useEffect, useState } from "react";
import { ExternalSessions } from "../components/sessions/ExternalSessions";
import { SessionRow } from "../components/sessions/SessionCard";
import { Button, Card, EmptyState, Input, PageHeader, Select } from "../components/ui";
import { api } from "../lib/api";
import type { ProviderId, Session, SessionStatus } from "../lib/types";
import { providerMeta } from "../lib/utils";
import { useApp } from "../stores/app";

type StatusFilter = "all" | "live" | "needs_input" | "resumable" | "failed" | "archived";

export function SessionList({ provider, projectId, title }: { provider?: ProviderId; projectId?: string; title?: string }) {
  const { sessions, projects, openNewSession } = useApp();
  const [query, setQuery] = useState("");
  const [prov, setProv] = useState<ProviderId | "">(provider ?? "");
  const [proj, setProj] = useState(projectId ?? "");
  const [status, setStatus] = useState<StatusFilter>("all");
  const [results, setResults] = useState<Session[] | null>(null);

  useEffect(() => setProv(provider ?? ""), [provider]);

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
    .sort((a, b) => (b.lastActivityAt ?? b.createdAt).localeCompare(a.lastActivityAt ?? a.createdAt));

  return (
    <div className="flex h-full flex-col">
      <PageHeader
        title={title ?? (provider ? `${providerMeta[provider].label} sessions` : "All sessions")}
        subtitle={`${list.length} session${list.length === 1 ? "" : "s"}`}
        actions={
          <Button variant="primary" onClick={() => openNewSession({ provider, projectId })}>
            <Plus /> New session
          </Button>
        }
      />
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-8 py-3">
        <div className="relative w-72">
          <Search className="absolute left-2.5 top-2 size-4 text-fg-subtle" />
          <Input className="pl-8" placeholder="Search name, folder, message, id…" value={query} onChange={(e) => setQuery(e.target.value)} />
        </div>
        {!provider && (
          <Select className="w-40" value={prov} onChange={(e) => setProv(e.target.value as ProviderId | "")} aria-label="Provider">
            <option value="">All agents</option>
            <option value="claude-code">Claude Code</option>
            <option value="codex">Codex</option>
          </Select>
        )}
        {!projectId && (
          <Select className="w-48" value={proj} onChange={(e) => setProj(e.target.value)} aria-label="Project">
            <option value="">All projects</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>{p.name}</option>
            ))}
          </Select>
        )}
        <Select className="w-40" value={status} onChange={(e) => setStatus(e.target.value as StatusFilter)} aria-label="Status">
          <option value="all">Any status</option>
          <option value="live">Running</option>
          <option value="needs_input">Needs input</option>
          <option value="resumable">Resumable</option>
          <option value="failed">Failed</option>
          <option value="archived">Archived</option>
        </Select>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-8 py-4">
        <Card className="overflow-hidden">
          {list.length === 0 ? (
            <EmptyState title="No sessions match" body={query ? "Try another search term or filter." : "Sessions you start will appear here, including after restarts."} />
          ) : (
            list.map((s) => <SessionRow key={s.id} session={s} showProject={!projectId} />)
          )}
        </Card>
        {!projectId && <ExternalSessions provider={provider} />}
      </div>
    </div>
  );
}

export function SessionsPage({ provider }: { provider?: ProviderId }) {
  return <SessionList provider={provider} />;
}

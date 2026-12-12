import { BookText, Brain, ChevronDown, ChevronRight, FolderGit2, History, PanelLeftClose, PanelLeftOpen, Pin, Plus, Search, Settings, SquareTerminal } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { useT, type MessageKey } from "../../i18n";
import type { Session } from "../../lib/types";
import { basename, cn, SESSION_COLORS, statusMeta } from "../../lib/utils";
import { inMode, runningInOrder, useMode, type Mode } from "../../lib/mode";
import { EXTERNAL_EVERY, externalLabel, refreshExternal, useExternal } from "../../lib/external";
import { useApp, type Route } from "../../stores/app";
import { ProviderMark, StatusDot } from "../badges";
import { QuotaBar } from "../QuotaBar";
import { ExternalSessionDialog } from "../sessions/ExternalSessionDialog";
import { contextLimit, useContextUse } from "../../lib/contextUse";
import { subagentSummary, useSubagents } from "../../lib/subagents";
import type { ExternalSession } from "../../lib/types";
import { Tooltip } from "../ui";

/** Running sessions are filtered by what they are doing, from their measured status. */
export type SessionFilter = "all" | "working" | "waiting" | "ready";
export const bucketOf = (s: Session): Exclude<SessionFilter, "all"> =>
  s.status === "waiting_for_input" ? "waiting" : s.status === "working" || s.status === "starting" ? "working" : "ready";

const FILTERS: { id: SessionFilter; label: MessageKey }[] = [
  { id: "all", label: "layout.filter.all" },
  { id: "working", label: "layout.filter.working" },
  { id: "waiting", label: "layout.filter.waiting" },
  { id: "ready", label: "layout.filter.ready" },
];

function FooterButton({ icon, label, active, onClick }: { icon: ReactNode; label: string; active?: boolean; onClick: () => void }) {
  return (
    <Tooltip label={label} side="top">
      <button
        onClick={onClick}
        aria-label={label}
        aria-current={active ? "page" : undefined}
        className={cn(
          "flex size-8 items-center justify-center rounded-md border transition-all [&>svg]:size-4",
          active ? "border-accent/50 bg-accent-soft text-accent shadow-glow" : "border-transparent text-fg-subtle hover:border-border-strong hover:bg-hover hover:text-fg",
        )}
      >
        {icon}
      </button>
    </Tooltip>
  );
}

/** One running session: status, name, agent, what it is doing and where; Alt+number opens it. */
function SessionItem({ session: s, index, active }: { session: Session; index: number; active: boolean }) {
  const t = useT();
  const ctx = useContextUse((st) => st.pct[s.id]);
  const ctxLimit = useApp((st) => contextLimit(st.settings));
  const ctxHigh = s.live && ctx != null && ctxLimit != null && ctx >= ctxLimit;
  const agents = useSubagents((st) => st.agents[s.id]);
  const age = useShortAge();
  const openInWorkspace = useApp((st) => st.openInWorkspace);
  const m = statusMeta[s.status];
  const waiting = s.status === "waiting_for_input";
  const where = s.worktreePath ? basename(s.worktreePath) : null;
  return (
    <button
      onClick={() => openInWorkspace(s.id)}
      aria-current={active ? "true" : undefined}
      className={cn(
        "group relative flex w-full items-start gap-2.5 rounded-lg border px-2.5 py-2 text-left transition-all",
        active
          ? "border-accent/50 bg-accent-soft shadow-glow"
          : waiting
            ? "border-warning/30 bg-warning/5 hover:border-warning/50"
            : "border-transparent hover:border-border-strong hover:bg-hover/60",
      )}
    >
      <span className="mt-[5px]">
        <StatusDot session={s} className={cn(waiting && "animate-ring")} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-1.5">
          <span className={cn("truncate text-[13px] font-semibold tracking-tight", active ? "text-fg" : "text-fg/90")}>{s.name}</span>
          {s.pinned && <Pin className="size-3 shrink-0 text-accent" aria-label={t("layout.pinned")} />}
          {s.color && <span className="size-1.5 shrink-0 rounded-full" style={{ background: SESSION_COLORS[s.color] }} />}
        </span>
        <span className="mt-0.5 flex min-w-0 items-center gap-1.5 text-[11px] leading-4 text-fg-subtle">
          <ProviderMark provider={s.provider} size={14} />
          <span className="shrink-0" style={{ color: m.color }}>{m.label}</span>
          {where && <span className="truncate">· {where}</span>}
          {s.live && agents && agents.length > 0 && (
            <span className="shrink-0 rounded bg-accent-soft px-1 text-accent" title={t("layout.subagentsTip", { list: subagentSummary(agents) })}>
              ⑂ {agents.length}
            </span>
          )}
          {ctxHigh && (
            <span className="shrink-0 rounded bg-warning/15 px-1 text-warning" title={t("layout.ctxHighTip", { pct: Math.round(ctx) })}>
              ctx {Math.round(ctx)}%
            </span>
          )}
        </span>
        {/* What the agent waits for (e.g. the command it asks to run), from its documented event. */}
        {waiting && s.lastMessage && (
          <span title={s.lastMessage} className="mt-1 line-clamp-2 break-all font-mono text-[11px] leading-4 text-warning">
            {s.lastMessage}
          </span>
        )}
      </span>
      <span className="flex shrink-0 flex-col items-end gap-0.5 text-[11px] tabular-nums leading-4 text-fg-subtle">
        {index < 9 ? (
          <Tooltip label={`Alt+${index + 1}`} side="right">
            <span className="group-hover:text-fg-muted">{index + 1}</span>
          </Tooltip>
        ) : (
          <span>&nbsp;</span>
        )}
        <span>{age(s.lastActivityAt ?? s.createdAt)}</span>
      </span>
    </button>
  );
}

const is = (r: Route, ...names: Route["name"][]) => names.includes(r.name);

/**
 * Agent sessions running on this computer outside DevCorePilot (another manager, a terminal, an
 * editor…). Claude's status comes from its documented list; the others are processes, status unknown.
 */
function ElsewhereSessions({ mode }: { mode: Mode }) {
  const t = useT();
  const all = useExternal((s) => s.running);
  const list = all.filter((s) => inMode(s, mode));
  const [open, setOpen] = useState(true);
  const [selected, setSelected] = useState<ExternalSession | null>(null);
  if (list.length === 0) return null;
  return (
    <div className="pb-2 pt-1">
      <button onClick={() => setOpen((o) => !o)} aria-expanded={open} className="flex w-full items-center gap-1 px-2.5 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-[0.16em] text-fg-subtle hover:text-fg-muted">
        {open ? <ChevronDown className="size-3" /> : <ChevronRight className="size-3" />}
        <span className="flex-1 truncate text-left">{t("sessions.ext.elsewhere")}</span>
        <span className="tabular-nums normal-case tracking-normal">{list.length}</span>
      </button>
      {open && (
        <div className="space-y-px">
          {list.map((s) => {
            const status = s.status === "busy" ? t("sessions.ext.busy") : s.status === "idle" ? t("sessions.ext.idle") : t("sessions.ext.statusUnknown");
            return (
              <button
                key={`${s.provider}:${s.providerSessionId || s.pid}`}
                onClick={() => setSelected(s)}
                title={s.cwd ?? undefined}
                className="flex w-full items-start gap-2.5 rounded-lg border border-transparent px-2.5 py-1.5 text-left transition-all hover:border-border-strong hover:bg-hover/60"
              >
                <span className="mt-[5px]">
                  {s.status === "busy" ? (
                    <span className="block size-2 animate-pulse-dot rounded-full bg-accent" />
                  ) : s.status === "idle" ? (
                    <span className="block size-2 rounded-full bg-success" />
                  ) : (
                    <span className="block size-2 rounded-full border border-fg-subtle" />
                  )}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[12.5px] text-fg/80">{externalLabel(s)}</span>
                  <span className="mt-0.5 flex min-w-0 items-center gap-1.5 text-[11px] leading-4 text-fg-subtle">
                    <ProviderMark provider={s.provider} size={14} />
                    <span className="shrink-0">{status}</span>
                    {s.launcher && <span className="truncate">· {s.launcher}</span>}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
      )}
      {selected && <ExternalSessionDialog session={selected} onClose={() => setSelected(null)} />}
    </div>
  );
}

/** Compact age of the last activity: "12s", "8 min", "3 h", "2 d". */
function useShortAge() {
  const t = useT();
  return (iso: string | null | undefined) => {
    const at = iso ? new Date(iso).getTime() : NaN;
    if (Number.isNaN(at)) return "";
    const s = Math.max(0, Math.round((Date.now() - at) / 1000));
    if (s < 60) return `${s}s`;
    if (s < 3600) return `${Math.round(s / 60)} min`;
    if (s < 86400) return `${Math.round(s / 3600)} h`;
    return t("layout.ageDays", { n: Math.round(s / 86400) });
  };
}

export function Sidebar() {
  const t = useT();
  const { route, navigate, sidebarCollapsed: collapsed, toggleSidebar, sessions, openNewSession, openInWorkspace, projects, panes, selectedSessionId } = useApp();
  const [mode, setMode] = useMode();
  const live = useMemo(() => runningInOrder(sessions, projects, mode), [sessions, projects, mode]);
  const [filter, setFilter] = useState<SessionFilter>("all");
  const counts = useMemo(() => {
    const c = { all: live.length, working: 0, waiting: 0, ready: 0 };
    for (const s of live) c[bucketOf(s)]++;
    return c;
  }, [live]);
  const shown = filter === "all" ? live : live.filter((s) => bucketOf(s) === filter);
  const inWorkspace = new Set(route.name === "workspace" ? [...panes.filter(Boolean), selectedSessionId] : []);
  const multiProject = new Set(live.map((s) => s.projectId ?? "")).size > 1;

  // Sessions running elsewhere on this computer: refreshed while the app runs.
  useEffect(() => {
    void refreshExternal();
    const id = window.setInterval(() => void refreshExternal(), EXTERNAL_EVERY);
    return () => window.clearInterval(id);
  }, []);

  // Alt+1…9 opens the n-th running session (numbers follow the full list, so they do not move with the filter).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const n = Number(e.key);
      if (!Number.isInteger(n) || n < 1 || n > 9 || !live[n - 1]) return;
      e.preventDefault();
      openInWorkspace(live[n - 1]!.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [live, openInWorkspace]);

  const footer = (
    <>
      <FooterButton icon={<SquareTerminal />} label={t("layout.workspace")} active={is(route, "workspace")} onClick={() => navigate({ name: "workspace" })} />
      <FooterButton icon={<FolderGit2 />} label={t("layout.projects")} active={is(route, "projects", "project")} onClick={() => navigate({ name: "projects" })} />
      <FooterButton icon={<History />} label={t("layout.history")} active={is(route, "sessions")} onClick={() => navigate({ name: "sessions" })} />
      <FooterButton icon={<BookText />} label={t("layout.promptLibrary")} active={is(route, "prompts")} onClick={() => navigate({ name: "prompts" })} />
      <FooterButton icon={<Brain />} label={t("layout.memory")} active={is(route, "memory")} onClick={() => navigate({ name: "memory" })} />
      <FooterButton icon={<Settings />} label={t("layout.settings")} active={is(route, "settings")} onClick={() => navigate({ name: "settings" })} />
    </>
  );

  if (collapsed) {
    return (
      <aside className="flex h-full w-[56px] shrink-0 flex-col items-center gap-2 border-r border-border bg-bg-subtle py-3 font-mono">
        <button onClick={() => navigate({ name: "workspace" })} aria-label="DevCorePilot" className="flex size-8 items-center justify-center rounded-lg bg-accent text-[13px] font-bold text-accent-fg shadow-glow">D</button>
        <Tooltip label={t("layout.newSession")} side="right">
          <button onClick={() => openNewSession()} aria-label={t("layout.newSession")} className="flex size-8 items-center justify-center rounded-md border border-accent/40 text-accent hover:bg-accent-soft [&>svg]:size-4"><Plus /></button>
        </Tooltip>
        <div className="mt-1 flex min-h-0 flex-1 flex-col items-center gap-1 overflow-y-auto">
          {live.map((s, i) => (
            <Tooltip key={s.id} label={`${s.name} · ${statusMeta[s.status].label}`} side="right">
              <button
                onClick={() => openInWorkspace(s.id)}
                className={cn("relative flex size-8 items-center justify-center rounded-md border text-[11px] tabular-nums", inWorkspace.has(s.id) ? "border-accent/50 bg-accent-soft text-fg shadow-glow" : "border-transparent text-fg-muted hover:bg-hover")}
              >
                {i < 9 ? i + 1 : "·"}
                <StatusDot session={s} className={cn("absolute right-0.5 top-0.5 size-1.5", s.status === "waiting_for_input" && "animate-ring")} />
              </button>
            </Tooltip>
          ))}
        </div>
        <div className="flex flex-col items-center gap-1 border-t border-border pt-2">
          {footer}
          <FooterButton icon={<PanelLeftOpen />} label={t("layout.expandSidebar")} onClick={toggleSidebar} />
        </div>
      </aside>
    );
  }

  return (
    <aside className="flex h-full w-[280px] shrink-0 flex-col border-r border-border bg-bg-subtle font-mono">
      {/* Brand and new session */}
      <div className="flex items-center gap-2.5 px-3 pb-2 pt-3">
        <button onClick={() => navigate({ name: "workspace" })} className="flex min-w-0 flex-1 items-center gap-2.5 text-left">
          <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-accent text-[13px] font-bold text-accent-fg shadow-glow">D</span>
          <span className="truncate text-[14px] font-bold tracking-tight text-fg">DevCorePilot</span>
        </button>
        <Tooltip label="Ctrl+N">
          <button onClick={() => openNewSession()} className="flex h-8 shrink-0 items-center gap-1 rounded-md bg-accent px-2.5 text-[12px] font-semibold text-accent-fg shadow-glow transition-transform hover:brightness-110 active:scale-[0.97] [&>svg]:size-3.5">
            <Plus /> {t("layout.newShort")}
          </button>
        </Tooltip>
      </div>

      {/* Display mode: Claude Code only, or every agent */}
      <div className="px-3 pb-2">
        <div role="radiogroup" aria-label={t("layout.mode")} className="grid grid-cols-2 gap-0.5 rounded-lg border border-border bg-bg p-0.5">
          {(["claude", "all"] as Mode[]).map((m) => (
            <button
              key={m}
              role="radio"
              aria-checked={mode === m}
              onClick={() => setMode(m)}
              className={cn(
                "flex h-7 items-center justify-center gap-1.5 rounded-md text-[11.5px] font-semibold transition-all",
                mode === m ? "bg-accent text-accent-fg shadow-glow" : "text-fg-subtle hover:text-fg",
              )}
            >
              {m === "claude" ? "Claude" : t("layout.modeAll")}
            </button>
          ))}
        </div>
      </div>

      {/* Search: the command palette (sessions, memory, pages, actions) */}
      <div className="px-3 pb-2">
        <button
          onClick={() => window.dispatchEvent(new Event("dcp:open-palette"))}
          className="flex h-8 w-full items-center gap-2 rounded-md border border-border bg-bg px-2.5 text-[12px] text-fg-subtle transition-colors hover:border-accent/40 hover:text-fg-muted"
        >
          <Search className="size-3.5 shrink-0" />
          <span className="flex-1 truncate text-left">{t("layout.search")}</span>
          <kbd className="rounded border border-border-strong px-1 text-[10px] text-fg-muted">Ctrl K</kbd>
        </button>
      </div>

      {/* Filters by measured status */}
      <div className="grid grid-cols-2 gap-1.5 px-3 pb-3">
        {FILTERS.map((f) => (
          <button
            key={f.id}
            onClick={() => setFilter(f.id)}
            aria-pressed={filter === f.id}
            className={cn(
              "flex h-7 items-center justify-center gap-1.5 rounded-md border text-[11.5px] transition-all",
              filter === f.id ? "border-accent/60 bg-accent-soft text-fg shadow-glow" : "border-border text-fg-muted hover:border-border-strong hover:text-fg",
            )}
          >
            {t(f.label)}
            <span className={cn("tabular-nums font-semibold", counts[f.id] > 0 && f.id === "waiting" ? "text-warning" : counts[f.id] > 0 ? "text-accent" : "text-fg-subtle")}>{counts[f.id]}</span>
          </button>
        ))}
      </div>

      {/* Running sessions */}
      <div className="min-h-0 flex-1 overflow-y-auto px-2">
        {shown.length === 0 ? (
          <div className="px-3 py-8 text-center text-[12px] text-fg-subtle">
            {live.length === 0 ? t("layout.noRunning") : t("layout.noRunningMatch")}
            {live.length === 0 && (
              <button onClick={() => openNewSession()} className="mx-auto mt-3 block rounded-md border border-accent/40 px-3 py-1.5 text-accent hover:bg-accent-soft">
                {t("layout.newSession")}
              </button>
            )}
          </div>
        ) : (
          <div className="space-y-1 pb-2">
            {shown.map((s, i) => {
              const header =
                multiProject && (i === 0 || shown[i - 1]!.projectId !== s.projectId)
                  ? projects.find((p) => p.id === s.projectId)?.name ?? t("layout.noProject")
                  : null;
              return (
                <div key={s.id}>
                  {header && <div className="truncate px-2.5 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-[0.16em] text-fg-subtle">{header}</div>}
                  <SessionItem session={s} index={live.indexOf(s)} active={inWorkspace.has(s.id)} />
                </div>
              );
            })}
          </div>
        )}
        <ElsewhereSessions mode={mode} />
      </div>

      {/* Quotas and navigation */}
      <div className="border-t border-border px-3 py-2">
        <QuotaBar collapsed={false} />
      </div>
      <div className="flex items-center justify-between gap-1 border-t border-border px-3 py-2">
        <div className="flex items-center gap-1">{footer}</div>
        <FooterButton icon={<PanelLeftClose />} label={t("layout.collapseSidebar")} onClick={toggleSidebar} />
      </div>
    </aside>
  );
}

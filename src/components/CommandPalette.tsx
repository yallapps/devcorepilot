import { BarChart3, BookText, Brain, Command, FolderGit2, LayoutDashboard, Layers, Plus, Search, Send, Settings, SquareTerminal } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import type { SearchHit } from "../lib/types";
import { AGENTS, cn, providerMeta } from "../lib/utils";
import { useLang, useT, type MessageKey } from "../i18n";
import { selectSessionsSorted, useApp } from "../stores/app";
import { inMode, modeOf } from "../lib/mode";
import { ProviderMark } from "./badges";

interface Item {
  id: string;
  section: MessageKey;
  label: string;
  hint?: ReactNode;
  icon: ReactNode;
  run: () => void;
}

/** Highlights the `[matched]` parts of a search snippet. */
export function Snippet({ text }: { text: string }) {
  const parts = text.split(/(\[[^\]]*\])/g);
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith("[") && p.endsWith("]") ? (
          <mark key={i} className="rounded bg-accent-soft px-0.5 text-fg">{p.slice(1, -1)}</mark>
        ) : (
          <span key={i}>{p}</span>
        ),
      )}
    </>
  );
}

/**
 * Ctrl/⌘+K: actions, sessions by name, and full-text search in conversations (prompts and agent
 * replies recorded from documented events) and in the AI memory. Prefix ">" for actions only.
 */
export function CommandPalette({ open, onClose, onBroadcast }: { open: boolean; onClose: () => void; onBroadcast: () => void }) {
  const { sessions, navigate, openNewSession, openInWorkspace, selectSession } = useApp();
  const t = useT();
  const lang = useLang();
  const [q, setQ] = useState("");
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQ("");
      setHits([]);
      setActive(0);
      window.setTimeout(() => input.current?.focus(), 0);
    }
  }, [open]);

  const actionsOnly = q.startsWith(">");
  const term = (actionsOnly ? q.slice(1) : q).trim().toLowerCase();
  useEffect(() => {
    if (!open || actionsOnly || term.length < 2) {
      setHits([]);
      return;
    }
    const t = window.setTimeout(() => api.globalSearch(term, 12).then(setHits, () => setHits([])), 150);
    return () => window.clearTimeout(t);
  }, [open, term, actionsOnly]);

  const openSession = (id: string) => {
    const s = useApp.getState().sessions[id];
    if (s?.live) openInWorkspace(id);
    else {
      selectSession(id);
      navigate({ name: "sessions" });
    }
  };

  const items = useMemo<Item[]>(() => {
    const go = (fn: () => void) => () => {
      onClose();
      fn();
    };
    const actions: Item[] = ([
      { id: "new", section: "layout.palette.actions", label: t("layout.palette.newSession"), icon: <Plus />, hint: "Ctrl N", run: go(() => openNewSession()) },
      { id: "ws", section: "layout.palette.actions", label: t("layout.palette.goWorkspace"), icon: <SquareTerminal />, run: go(() => navigate({ name: "workspace" })) },
      { id: "all", section: "layout.palette.actions", label: t("layout.palette.allSessions"), icon: <Layers />, run: go(() => navigate({ name: "sessions" })) },
      { id: "bc", section: "layout.palette.actions", label: t("layout.palette.broadcast"), icon: <Send />, run: go(onBroadcast) },
      { id: "mem", section: "layout.palette.actions", label: t("layout.palette.memory"), icon: <Brain />, run: go(() => navigate({ name: "memory" })) },
      { id: "use", section: "layout.palette.actions", label: t("layout.palette.usage"), icon: <BarChart3 />, run: go(() => navigate({ name: "analytics" })) },
      { id: "set", section: "layout.palette.actions", label: t("layout.palette.settings"), icon: <Settings />, hint: "Ctrl ,", run: go(() => navigate({ name: "settings" })) },
      // Pages that are no longer in the sidebar (redesign) stay one search away.
      { id: "dash", section: "layout.palette.actions", label: t("layout.dashboard"), icon: <LayoutDashboard />, run: go(() => navigate({ name: "dashboard" })) },
      { id: "proj", section: "layout.palette.actions", label: t("layout.projects"), icon: <FolderGit2 />, run: go(() => navigate({ name: "projects" })) },
      { id: "prm", section: "layout.palette.actions", label: t("layout.promptLibrary"), icon: <BookText />, run: go(() => navigate({ name: "prompts" })) },
      ...AGENTS.filter((p) => inMode({ provider: p }, modeOf(useApp.getState().settings))).map((p) => ({
        id: `agent-${p}`,
        section: "layout.palette.actions" as MessageKey,
        label: providerMeta[p].label,
        icon: <ProviderMark provider={p} size={16} />,
        run: go(() => navigate({ name: "provider", id: p })),
      })),
    ] as Item[]).filter((a) => !term || a.label.toLowerCase().includes(term));
    if (actionsOnly) return actions;
    const byName: Item[] = selectSessionsSorted(sessions)
      .filter((s) => !s.archived && inMode(s, modeOf(useApp.getState().settings)) && (!term || s.name.toLowerCase().includes(term)))
      .slice(0, 8)
      .map((s) => ({
        id: `s:${s.id}`,
        section: "layout.palette.sessions",
        label: s.name,
        hint: s.live ? t("layout.running").toLowerCase() : t(`status.${s.status}` as MessageKey),
        icon: <ProviderMark provider={s.provider} size={14} />,
        run: go(() => openSession(s.id)),
      }));
    const named = new Set(byName.map((i) => i.id.slice(2)));
    const found: Item[] = hits
      .filter((h) => !(h.kind === "session" && named.has(h.id)))
      .map((h) => ({
        id: `${h.kind}:${h.id}`,
        section: h.kind === "session" ? "layout.palette.foundConv" : "layout.palette.foundMem",
        label: h.title,
        hint: <Snippet text={h.snippet} />,
        icon: h.kind === "session" && h.provider ? <ProviderMark provider={h.provider} size={14} /> : <Brain />,
        run: go(() => (h.kind === "session" ? openSession(h.id) : navigate({ name: "memory" }))),
      }));
    return [...actions, ...byName, ...found];
  }, [sessions, hits, term, actionsOnly, lang]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => setActive(0), [items.length]);
  if (!open) return null;

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") onClose();
    else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(items.length - 1, a + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      items[active]?.run();
    }
  };

  let lastSection = "";
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 pt-[12vh]" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-label={t("layout.palette.dialog")}
        className="w-[640px] max-w-[92vw] overflow-hidden rounded-xl border border-border bg-panel shadow-2xl"
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 border-b border-border px-3">
          <Search className="size-4 text-fg-subtle" />
          <input
            ref={input}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={onKey}
            placeholder={t("layout.palette.placeholder")}
            className="h-11 flex-1 bg-transparent text-[13px] outline-none placeholder:text-fg-subtle"
            aria-label={t("layout.palette.input")}
          />
          <span className="flex items-center gap-0.5 text-[10px] text-fg-subtle"><Command className="size-3" />K</span>
        </div>
        <div className="max-h-[56vh] overflow-y-auto py-1" role="listbox">
          {items.length === 0 && <div className="px-4 py-6 text-center text-xs text-fg-subtle">{t("layout.palette.noResult")}</div>}
          {items.map((it, i) => {
            const header = it.section !== lastSection ? it.section : null;
            lastSection = it.section;
            return (
              <div key={it.id}>
                {header && <div className="px-3 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{t(header)}</div>}
                <button
                  role="option"
                  aria-selected={i === active}
                  onMouseEnter={() => setActive(i)}
                  onClick={it.run}
                  className={cn("flex w-full items-center gap-2.5 px-3 py-1.5 text-left text-[13px] [&_svg]:size-4", i === active ? "bg-accent-soft text-fg" : "text-fg-muted")}
                >
                  <span className="shrink-0 text-fg-subtle">{it.icon}</span>
                  <span className="shrink-0 truncate">{it.label}</span>
                  {it.hint && <span className="ml-auto truncate text-[11px] text-fg-subtle">{it.hint}</span>}
                </button>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

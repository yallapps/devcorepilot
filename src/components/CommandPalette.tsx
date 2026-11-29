import { BarChart3, Brain, Command, Layers, Plus, Search, Send, Settings, SquareTerminal } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import type { SearchHit } from "../lib/types";
import { cn } from "../lib/utils";
import { selectSessionsSorted, useApp } from "../stores/app";
import { ProviderMark } from "./badges";

interface Item {
  id: string;
  section: "Actions" | "Sessions" | "Found in conversations" | "Found in memory";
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
      { id: "new", section: "Actions", label: "New session", icon: <Plus />, hint: "Ctrl N", run: go(() => openNewSession()) },
      { id: "ws", section: "Actions", label: "Go to workspace", icon: <SquareTerminal />, run: go(() => navigate({ name: "workspace" })) },
      { id: "all", section: "Actions", label: "All sessions", icon: <Layers />, run: go(() => navigate({ name: "sessions" })) },
      { id: "bc", section: "Actions", label: "Queue a prompt in several sessions…", icon: <Send />, run: go(onBroadcast) },
      { id: "mem", section: "Actions", label: "Memory", icon: <Brain />, run: go(() => navigate({ name: "memory" })) },
      { id: "use", section: "Actions", label: "Usage analytics", icon: <BarChart3 />, run: go(() => navigate({ name: "analytics" })) },
      { id: "set", section: "Actions", label: "Settings", icon: <Settings />, hint: "Ctrl ,", run: go(() => navigate({ name: "settings" })) },
    ] as Item[]).filter((a) => !term || a.label.toLowerCase().includes(term));
    if (actionsOnly) return actions;
    const byName: Item[] = selectSessionsSorted(sessions)
      .filter((s) => !s.archived && (!term || s.name.toLowerCase().includes(term)))
      .slice(0, 8)
      .map((s) => ({
        id: `s:${s.id}`,
        section: "Sessions",
        label: s.name,
        hint: s.live ? "running" : s.status,
        icon: <ProviderMark provider={s.provider} size={14} />,
        run: go(() => openSession(s.id)),
      }));
    const named = new Set(byName.map((i) => i.id.slice(2)));
    const found: Item[] = hits
      .filter((h) => !(h.kind === "session" && named.has(h.id)))
      .map((h) => ({
        id: `${h.kind}:${h.id}`,
        section: h.kind === "session" ? "Found in conversations" : "Found in memory",
        label: h.title,
        hint: <Snippet text={h.snippet} />,
        icon: h.kind === "session" && h.provider ? <ProviderMark provider={h.provider} size={14} /> : <Brain />,
        run: go(() => (h.kind === "session" ? openSession(h.id) : navigate({ name: "memory" }))),
      }));
    return [...actions, ...byName, ...found];
  }, [sessions, hits, term, actionsOnly]); // eslint-disable-line react-hooks/exhaustive-deps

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
        aria-label="Command palette"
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
            placeholder="Search sessions, conversations and memory… ( > for actions)"
            className="h-11 flex-1 bg-transparent text-[13px] outline-none placeholder:text-fg-subtle"
            aria-label="Command or search"
          />
          <span className="flex items-center gap-0.5 text-[10px] text-fg-subtle"><Command className="size-3" />K</span>
        </div>
        <div className="max-h-[56vh] overflow-y-auto py-1" role="listbox">
          {items.length === 0 && <div className="px-4 py-6 text-center text-xs text-fg-subtle">No result.</div>}
          {items.map((it, i) => {
            const header = it.section !== lastSection ? it.section : null;
            lastSection = it.section;
            return (
              <div key={it.id}>
                {header && <div className="px-3 pb-1 pt-2 text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{header}</div>}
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

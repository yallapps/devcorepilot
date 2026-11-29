import {
  BarChart3,
  BookText,
  Brain,
  FolderGit2,
  LayoutDashboard,
  Layers,
  PanelLeftClose,
  PanelLeftOpen,
  Pin,
  Plus,
  Settings,
  SquareTerminal,
} from "lucide-react";
import type { ReactNode } from "react";
import { useT } from "../../i18n";
import { AGENTS, cn, providerMeta, SESSION_COLORS } from "../../lib/utils";
import { selectSessionsSorted, useApp, type Route } from "../../stores/app";
import { ProviderMark, StatusDot } from "../badges";
import { QuotaBar } from "../QuotaBar";
import { Button, Kbd, Tooltip } from "../ui";

function NavItem({
  icon,
  label,
  active,
  onClick,
  count,
  collapsed,
}: {
  icon: ReactNode;
  label: string;
  active: boolean;
  onClick: () => void;
  count?: number;
  collapsed: boolean;
}) {
  const btn = (
    <button
      onClick={onClick}
      className={cn(
        "group flex h-8 w-full items-center gap-2.5 rounded-md px-2.5 text-[13px] transition-colors [&>svg]:size-4 [&>svg]:shrink-0",
        active ? "bg-hover text-fg" : "text-fg-muted hover:bg-hover/60 hover:text-fg",
        collapsed && "justify-center px-0",
      )}
      aria-current={active ? "page" : undefined}
    >
      {icon}
      {!collapsed && <span className="flex-1 truncate text-left">{label}</span>}
      {!collapsed && count != null && count > 0 && (
        <span className="rounded bg-panel-2 px-1.5 text-[10px] font-medium text-fg-muted">{count}</span>
      )}
    </button>
  );
  return collapsed ? (
    <Tooltip label={label} side="right">
      {btn}
    </Tooltip>
  ) : (
    btn
  );
}

const is = (r: Route, name: Route["name"], extra?: (r: Route) => boolean) => r.name === name && (!extra || extra(r));

export function Sidebar() {
  const t = useT();
  const { route, navigate, sidebarCollapsed: collapsed, toggleSidebar, sessions, openNewSession, openInWorkspace } = useApp();
  const all = selectSessionsSorted(sessions);
  const live = all.filter((s) => s.live);
  const countBy = (p: string) => live.filter((s) => s.provider === p).length;

  return (
    <aside
      className={cn(
        "flex h-full shrink-0 flex-col border-r border-border bg-bg-subtle transition-[width] duration-200",
        collapsed ? "w-[52px]" : "w-[232px]",
      )}
    >
      <div className={cn("flex h-12 items-center gap-2 px-3", collapsed && "justify-center px-0")}>
        <div className="flex size-6 items-center justify-center rounded-md bg-accent text-[11px] font-bold text-white shadow-sm">
          D
        </div>
        {!collapsed && (
          <div className="min-w-0 flex-1 leading-tight">
            <div className="truncate text-[13px] font-semibold tracking-tight">DevCorePilot</div>
            <div className="truncate text-[10px] text-fg-subtle">{t("layout.byYallApps")}</div>
          </div>
        )}
      </div>

      <div className={cn("px-2 pb-2", collapsed && "px-1.5")}>
        {collapsed ? (
          <Tooltip label={t("layout.newSession")} side="right">
            <Button variant="primary" size="icon" className="w-full" onClick={() => openNewSession()} aria-label={t("layout.newSession")}>
              <Plus />
            </Button>
          </Tooltip>
        ) : (
          <Button variant="primary" className="w-full justify-between" onClick={() => openNewSession()}>
            <span className="flex items-center gap-1.5">
              <Plus /> {t("layout.newSession")}
            </span>
            <Kbd>Ctrl N</Kbd>
          </Button>
        )}
      </div>

      <nav className={cn("flex flex-col gap-0.5 px-2", collapsed && "px-1.5")}>
        <NavItem collapsed={collapsed} icon={<LayoutDashboard />} label={t("layout.dashboard")} active={is(route, "dashboard")} onClick={() => navigate({ name: "dashboard" })} />
        <NavItem collapsed={collapsed} icon={<SquareTerminal />} label={t("layout.workspace")} active={is(route, "workspace")} onClick={() => navigate({ name: "workspace" })} count={live.length} />
        <NavItem collapsed={collapsed} icon={<FolderGit2 />} label={t("layout.projects")} active={is(route, "projects") || is(route, "project")} onClick={() => navigate({ name: "projects" })} />
        <NavItem collapsed={collapsed} icon={<Layers />} label={t("layout.allSessions")} active={is(route, "sessions", (r) => r.name === "sessions" && !r.provider)} onClick={() => navigate({ name: "sessions" })} />
        {AGENTS.map((p) => (
          <NavItem key={p} collapsed={collapsed} icon={<ProviderMark provider={p} size={16} />} label={providerMeta[p].label} active={is(route, "provider", (r) => r.name === "provider" && r.id === p)} onClick={() => navigate({ name: "provider", id: p })} count={countBy(p)} />
        ))}
        <NavItem collapsed={collapsed} icon={<BookText />} label={t("layout.promptLibrary")} active={is(route, "prompts")} onClick={() => navigate({ name: "prompts" })} />
        <NavItem collapsed={collapsed} icon={<Brain />} label={t("layout.memory")} active={is(route, "memory")} onClick={() => navigate({ name: "memory" })} />
        <NavItem collapsed={collapsed} icon={<BarChart3 />} label={t("layout.usageAnalytics")} active={is(route, "analytics")} onClick={() => navigate({ name: "analytics" })} />
      </nav>

      {!collapsed && live.length > 0 && (
        <div className="mt-4 min-h-0 flex-1 overflow-y-auto px-2">
          <div className="px-2.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-fg-subtle">{t("layout.running")}</div>
          {live.map((s) => (
            <button
              key={s.id}
              onClick={() => openInWorkspace(s.id)}
              className="flex h-7 w-full items-center gap-2 rounded-md px-2.5 text-left text-xs text-fg-muted hover:bg-hover/60 hover:text-fg"
            >
              <StatusDot session={s} />
              <span className="truncate">{s.name}</span>
              {s.pinned && <Pin className="ml-auto size-3 shrink-0 text-accent" aria-label={t("layout.pinned")} />}
              {s.color && <span className={cn("size-1.5 shrink-0 rounded-full", !s.pinned && "ml-auto")} style={{ background: SESSION_COLORS[s.color] }} />}
            </button>
          ))}
        </div>
      )}

      <div className={cn("mt-auto flex flex-col gap-0.5 border-t border-border p-2", collapsed && "px-1.5")}>
        <QuotaBar collapsed={collapsed} />
        <NavItem collapsed={collapsed} icon={<Settings />} label={t("layout.settings")} active={is(route, "settings")} onClick={() => navigate({ name: "settings" })} />
        <NavItem
          collapsed={collapsed}
          icon={collapsed ? <PanelLeftOpen /> : <PanelLeftClose />}
          label={collapsed ? t("layout.expandSidebar") : t("layout.collapseSidebar")}
          active={false}
          onClick={toggleSidebar}
        />
      </div>
    </aside>
  );
}

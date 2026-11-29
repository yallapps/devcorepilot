import { create } from "zustand";
import { api, errorMessage } from "../lib/api";
import { tr } from "../i18n";
import type {
  AppInfo,
  QuotaView,
  Project,
  ProviderDetection,
  ProviderEntry,
  ProviderId,
  Session,
} from "../lib/types";

export type Route =
  | { name: "welcome" }
  | { name: "dashboard" }
  | { name: "projects" }
  | { name: "project"; id: string }
  | { name: "sessions"; provider?: ProviderId }
  | { name: "workspace" }
  | { name: "provider"; id: ProviderId }
  | { name: "prompts" }
  | { name: "analytics" }
  | { name: "memory" }
  | { name: "settings"; section?: string }
  | { name: "recovery" };

export type Layout = "1" | "2" | "4";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  title: string;
  body?: string;
}

interface AppStore {
  route: Route;
  navigate: (r: Route) => void;

  info: AppInfo | null;
  /** Incremented when the session host connection is replaced (terminals re-attach). */
  backendEpoch: number;
  bumpBackendEpoch: () => void;
  /** Latest provider quota windows (measured) and the usage ceiling. */
  quota: QuotaView | null;
  refreshQuota: () => Promise<void>;
  booted: boolean;
  bootError: string | null;
  boot: () => Promise<void>;

  // UI chrome
  sidebarCollapsed: boolean;
  rightPanelOpen: boolean;
  toggleSidebar: () => void;
  toggleRightPanel: () => void;
  theme: "dark" | "light" | "system";
  setTheme: (t: "dark" | "light" | "system") => void;

  // settings (persisted in SQLite)
  settings: Record<string, unknown>;
  setSetting: (key: string, value: unknown) => Promise<void>;

  // providers
  providers: ProviderEntry[];
  detections: Partial<Record<ProviderId, ProviderDetection>>;
  detecting: boolean;
  detectProviders: () => Promise<void>;
  loadProviders: () => Promise<void>;

  // projects
  projects: Project[];
  loadProjects: () => Promise<void>;
  upsertProject: (p: Project) => void;
  removeProject: (id: string) => void;

  // sessions
  sessions: Record<string, Session>;
  loadSessions: () => Promise<void>;
  upsertSession: (s: Partial<Session> & { id: string }) => void;
  dropSession: (id: string) => void;

  // workspace
  layout: Layout;
  panes: (string | null)[];
  activePane: number;
  setLayout: (l: Layout) => void;
  openInWorkspace: (sessionId: string, pane?: number) => void;
  setActivePane: (i: number) => void;
  closePane: (i: number) => void;
  selectedSessionId: string | null;
  selectSession: (id: string | null) => void;

  // dialogs
  newSessionOpen: boolean;
  newSessionDefaults: { provider?: ProviderId; projectId?: string; worktreePath?: string; initialPrompt?: string; name?: string };
  openNewSession: (d?: AppStore["newSessionDefaults"]) => void;
  closeNewSession: () => void;

  // toasts
  toasts: Toast[];
  toast: (t: Omit<Toast, "id">) => void;
  dismissToast: (id: number) => void;
}

let toastSeq = 1;

function applyTheme(t: "dark" | "light" | "system") {
  const resolved =
    t === "system" ? (window.matchMedia?.("(prefers-color-scheme: light)").matches ? "light" : "dark") : t;
  document.documentElement.dataset.theme = resolved;
}

const paneCount = (l: Layout) => Number(l);

export const useApp = create<AppStore>((set, get) => ({
  route: { name: "dashboard" },
  navigate: (route) => set({ route }),

  info: null,
  quota: null,
  refreshQuota: async () => {
    try {
      set({ quota: await api.usageQuota() });
    } catch {
      /* keep the last value */
    }
  },
  backendEpoch: 0,
  bumpBackendEpoch: () => {
    set((s) => ({ backendEpoch: s.backendEpoch + 1 }));
    void api.appInfo().then((info) => set({ info })).catch(() => {});
  },
  booted: false,
  bootError: null,
  boot: async () => {
    try {
      const [info, settings] = await Promise.all([api.appInfo(), api.settingsGet()]);
      const theme = (settings["appearance.theme"] as AppStore["theme"]) ?? "dark";
      applyTheme(theme);
      const ws = (settings["ui.workspace"] as { layout?: Layout; panes?: (string | null)[] } | undefined) ?? {};
      const layout: Layout = ws.layout ?? "1";
      set({
        info,
        settings,
        theme,
        layout,
        panes: Array.from({ length: paneCount(layout) }, (_, i) => ws.panes?.[i] ?? null),
        sidebarCollapsed: Boolean(settings["ui.sidebarCollapsed"]),
        rightPanelOpen: settings["ui.rightPanelOpen"] !== false,
      });
      await Promise.all([get().loadProjects(), get().loadSessions(), get().loadProviders()]);
      const firstRunDone = Boolean(settings["onboarding.completed"]);
      const startup = (settings["startup.page"] as "dashboard" | "workspace" | "sessions" | undefined) ?? "dashboard";
      set({ booted: true, route: firstRunDone ? { name: startup } : { name: "welcome" } });
      void get().detectProviders();
    } catch (e) {
      set({ bootError: errorMessage(e), booted: true });
    }
  },

  sidebarCollapsed: false,
  rightPanelOpen: true,
  toggleSidebar: () => {
    const v = !get().sidebarCollapsed;
    set({ sidebarCollapsed: v });
    void api.settingSet("ui.sidebarCollapsed", v).catch(() => {});
  },
  toggleRightPanel: () => {
    const v = !get().rightPanelOpen;
    set({ rightPanelOpen: v });
    void api.settingSet("ui.rightPanelOpen", v).catch(() => {});
  },
  theme: "dark",
  setTheme: (theme) => {
    applyTheme(theme);
    set({ theme });
    void get().setSetting("appearance.theme", theme);
  },

  settings: {},
  setSetting: async (key, value) => {
    set({ settings: { ...get().settings, [key]: value } });
    try {
      await api.settingSet(key, value);
    } catch (e) {
      get().toast({ kind: "error", title: tr("layout.app.saveSettingFailed"), body: errorMessage(e) });
    }
  },

  providers: [],
  detections: {},
  detecting: false,
  loadProviders: async () => set({ providers: await api.providersList() }),
  detectProviders: async () => {
    set({ detecting: true });
    try {
      const list = await api.providersDetect();
      const detections: AppStore["detections"] = {};
      for (const d of list) detections[d.provider] = d;
      set({ detections });
    } catch (e) {
      get().toast({ kind: "error", title: tr("layout.app.detectFailed"), body: errorMessage(e) });
    } finally {
      set({ detecting: false });
    }
  },

  projects: [],
  loadProjects: async () => set({ projects: await api.projectsList() }),
  upsertProject: (p) => {
    const rest = get().projects.filter((x) => x.id !== p.id);
    set({ projects: [p, ...rest] });
  },
  removeProject: (id) => set({ projects: get().projects.filter((p) => p.id !== id) }),

  sessions: {},
  loadSessions: async () => {
    const list = await api.sessionsList({ includeArchived: true, limit: 2000 });
    set({ sessions: Object.fromEntries(list.map((s) => [s.id, s])) });
  },
  upsertSession: (s) => {
    const prev = get().sessions[s.id];
    const merged = { ...(prev ?? {}), ...s } as Session;
    set({ sessions: { ...get().sessions, [s.id]: merged } });
  },
  dropSession: (id) => {
    const { [id]: _, ...rest } = get().sessions;
    set({
      sessions: rest,
      panes: get().panes.map((p) => (p === id ? null : p)),
      selectedSessionId: get().selectedSessionId === id ? null : get().selectedSessionId,
    });
  },

  layout: "1",
  panes: [null],
  activePane: 0,
  setLayout: (layout) => {
    const n = paneCount(layout);
    const current = get().panes;
    const panes = Array.from({ length: n }, (_, i) => current[i] ?? null);
    // Keep sessions from collapsed panes visible by moving them into the remaining slots.
    for (const extra of current.slice(n)) {
      if (extra && !panes.includes(extra)) {
        const free = panes.indexOf(null);
        if (free >= 0) panes[free] = extra;
      }
    }
    set({ layout, panes, activePane: Math.min(get().activePane, n - 1) });
    void api.settingSet("ui.workspace", { layout, panes }).catch(() => {});
  },
  openInWorkspace: (sessionId, pane) => {
    const panes = [...get().panes];
    const existing = panes.indexOf(sessionId);
    let target = pane ?? (existing >= 0 ? existing : get().activePane);
    if (pane === undefined && existing < 0 && panes[target] !== null) {
      const free = panes.indexOf(null);
      if (free >= 0) target = free;
    }
    if (existing >= 0 && existing !== target) panes[existing] = null;
    panes[target] = sessionId;
    set({ panes, activePane: target, selectedSessionId: sessionId, route: { name: "workspace" } });
    void api.settingSet("ui.workspace", { layout: get().layout, panes }).catch(() => {});
  },
  setActivePane: (i) => set({ activePane: i, selectedSessionId: get().panes[i] ?? get().selectedSessionId }),
  closePane: (i) => {
    const panes = [...get().panes];
    panes[i] = null;
    set({ panes });
    void api.settingSet("ui.workspace", { layout: get().layout, panes }).catch(() => {});
  },
  selectedSessionId: null,
  selectSession: (id) => set({ selectedSessionId: id }),

  newSessionOpen: false,
  newSessionDefaults: {},
  openNewSession: (d = {}) => set({ newSessionOpen: true, newSessionDefaults: d }),
  closeNewSession: () => set({ newSessionOpen: false }),

  toasts: [],
  toast: (t) => {
    const id = toastSeq++;
    set({ toasts: [...get().toasts, { ...t, id }] });
    setTimeout(() => get().dismissToast(id), t.kind === "error" ? 7000 : 4000);
  },
  dismissToast: (id) => set({ toasts: get().toasts.filter((t) => t.id !== id) }),
}));

/** Pinned sessions first, then most recently active. */
export const selectSessionsSorted = (sessions: Record<string, Session>) =>
  Object.values(sessions).sort(
    (a, b) =>
      Number(Boolean(b.pinned)) - Number(Boolean(a.pinned)) ||
      (b.lastActivityAt ?? b.createdAt).localeCompare(a.lastActivityAt ?? a.createdAt),
  );

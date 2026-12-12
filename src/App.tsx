import { AnimatePresence, motion } from "framer-motion";
import { AlertOctagon, CheckCircle2, Info, X } from "lucide-react";
import { useEffect, useState } from "react";
import { RightPanel } from "./components/layout/RightPanel";
import { Sidebar } from "./components/layout/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { NewSessionDialog } from "./components/sessions/NewSessionDialog";
import { BroadcastDialog } from "./components/sessions/OrganizeDialogs";
import { Button, Dialog, Spinner, TooltipProvider } from "./components/ui";
import { refreshContextUse } from "./lib/contextUse";
import { watchSubagents } from "./lib/subagents";
import { api, isTauri, onOpenSession, onQuitRequested, onSessionBackendChanged, onSessionUpdated, onUsageUpdated } from "./lib/api";
import { AnalyticsPage } from "./pages/Analytics";
import { MemoryPage } from "./pages/Memory";
import { Dashboard } from "./pages/Dashboard";
import { ProjectDetail } from "./pages/ProjectDetail";
import { ProjectsPage } from "./pages/Projects";
import { PromptsPage } from "./pages/Prompts";
import { ProviderPage } from "./pages/Provider";
import { RecoveryPage } from "./pages/Recovery";
import { SessionsPage } from "./pages/Sessions";
import { SettingsPage } from "./pages/Settings";
import { WelcomePage } from "./pages/Welcome";
import { WorkspacePage } from "./pages/Workspace";
import { useT } from "./i18n";
import { LanguageSync } from "./i18n/LanguageSync";
import { UpdateBanner } from "./components/UpdateBanner";
import { OverlapWatcher } from "./components/git/Overlaps";
import { terminalFontMigration } from "./lib/fonts";
import { useApp } from "./stores/app";

function Toaster() {
  const { toasts, dismissToast } = useApp();
  const t = useT();
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-80 flex-col gap-2">
      <AnimatePresence>
        {toasts.map((toast) => (
          <motion.div
            key={toast.id}
            initial={{ opacity: 0, y: 8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 20 }}
            transition={{ duration: 0.16 }}
            className="pointer-events-auto flex items-start gap-2.5 rounded-lg border border-border-strong bg-panel p-3 shadow-2xl"
            role="status"
          >
            {toast.kind === "error" ? <AlertOctagon className="mt-0.5 size-4 shrink-0 text-danger" /> : toast.kind === "success" ? <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-success" /> : <Info className="mt-0.5 size-4 shrink-0 text-info" />}
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-medium">{toast.title}</div>
              {toast.body && <div className="selectable mt-0.5 break-words text-xs text-fg-muted">{toast.body}</div>}
            </div>
            <button aria-label={t("layout.dismiss")} onClick={() => dismissToast(toast.id)} className="text-fg-subtle hover:text-fg">
              <X className="size-3.5" />
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/**
 * Explicit Hide / Quit choice. With the session host, Quit leaves sessions running in the
 * background (the next start re-attaches them); "Stop & quit" ends them. In-process sessions
 * always stop on Quit and stay resumable through their provider.
 */
function QuitDialog() {
  const t = useT();
  const sessions = useApp((s) => s.sessions);
  const info = useApp((s) => s.info);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState<"keep" | "stop" | null>(null);
  const running = Object.values(sessions).filter((s) => s.live);
  const persistent = info?.sessionBackend === "detached-host";
  const n = running.length;
  useEffect(() => {
    if (!isTauri) return;
    const un = onQuitRequested(() => setOpen(true));
    return () => void un.then((f) => f());
  }, []);
  const quit = async (stop: boolean) => {
    setBusy(stop ? "stop" : "keep");
    await api.appQuit(stop);
  };
  return (
    <Dialog
      open={open}
      onOpenChange={setOpen}
      title={t("layout.quit.title")}
      width="max-w-lg"
      footer={
        <>
          <Button variant="ghost" onClick={() => setOpen(false)}>{t("common.cancel")}</Button>
          <Button onClick={async () => { setOpen(false); await api.appHide(); }}>{t("layout.quit.hide")}</Button>
          {persistent && n > 0 && (
            <Button loading={busy === "keep"} disabled={busy !== null} onClick={() => void quit(false)}>
              {t("layout.quit.keep", { n })}
            </Button>
          )}
          <Button variant="danger" loading={busy === "stop"} disabled={busy !== null} onClick={() => void quit(true)}>
            {n ? t("layout.quit.stop", { n }) : t("layout.quit.quit")}
          </Button>
        </>
      }
    >
      <div className="text-[13px] text-fg-muted">
        {n === 0 ? (
          t("layout.quit.none")
        ) : persistent ? (
          <>
            <b className="text-fg">{t("layout.quit.hostBold", { n })}</b> {t("layout.quit.hostRest")}
          </>
        ) : (
          <>
            <b className="text-fg">{t("layout.quit.runBold", { n })}</b> {t("layout.quit.runRest")}
          </>
        )}
      </div>
    </Dialog>
  );
}

function Palette() {
  const [open, setOpen] = useState(false);
  const [broadcast, setBroadcast] = useState(false);
  useEffect(() => {
    const on = () => setOpen(true);
    window.addEventListener("dcp:open-palette", on);
    return () => window.removeEventListener("dcp:open-palette", on);
  }, []);
  return (
    <>
      <CommandPalette open={open} onClose={() => setOpen(false)} onBroadcast={() => setBroadcast(true)} />
      <BroadcastDialog open={broadcast} onOpenChange={setBroadcast} />
    </>
  );
}

function useShortcuts() {
  const { openNewSession, toggleSidebar, toggleRightPanel, setLayout, navigate } = useApp();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod || e.shiftKey || e.altKey) return;
      const k = e.key.toLowerCase();
      // Ctrl+K belongs to the terminal (kill line) when it has focus; Ctrl+Shift+K works there.
      if (k === "k") {
        if ((e.target as HTMLElement | null)?.closest?.(".xterm")) return;
        e.preventDefault();
        window.dispatchEvent(new Event("dcp:open-palette"));
        return;
      }
      const map: Record<string, () => void> = {
        n: () => openNewSession(),
        b: toggleSidebar,
        j: toggleRightPanel,
        ",": () => navigate({ name: "settings" }),
        "1": () => { setLayout("1"); navigate({ name: "workspace" }); },
        "2": () => { setLayout("2"); navigate({ name: "workspace" }); },
        "4": () => { setLayout("4"); navigate({ name: "workspace" }); },
      };
      if (map[k]) {
        e.preventDefault();
        map[k]();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openNewSession, toggleSidebar, toggleRightPanel, setLayout, navigate]);
}

function Page() {
  const route = useApp((s) => s.route);
  switch (route.name) {
    case "welcome": return <WelcomePage />;
    case "dashboard": return <Dashboard />;
    case "projects": return <ProjectsPage />;
    case "project": return <ProjectDetail id={route.id} />;
    case "sessions": return <SessionsPage provider={route.provider} />;
    case "workspace": return null;
    case "provider": return <ProviderPage id={route.id} />;
    case "prompts": return <PromptsPage />;
    case "analytics": return <AnalyticsPage />;
    case "memory": return <MemoryPage />;
    case "settings": return <SettingsPage />;
    case "recovery": return <RecoveryPage />;
  }
}

export default function App() {
  const { booted, bootError, boot, upsertSession, route } = useApp();
  // Redesign: the terminals move to the built-in font once (a saved 0.4.0 default only).
  useEffect(() => {
    if (!booted) return;
    const st = useApp.getState();
    for (const [k, v] of Object.entries(terminalFontMigration(st.settings))) void st.setSetting(k, v);
  }, [booted]);
  const t = useT();
  useShortcuts();

  useEffect(() => {
    if (!isTauri) return;
    void boot();
    const un = onSessionUpdated((s) => upsertSession({ ...s, live: s.pid != null && !s.endedAt }));
    const un2 = onSessionBackendChanged(() => useApp.getState().bumpBackendEpoch());
    // Quotas: pushed on every new sample, re-read every minute so expired windows disappear.
    const refreshQuota = () => void useApp.getState().refreshQuota();
    refreshQuota();
    refreshContextUse(0);
    const unSub = watchSubagents();
    const un3 = onUsageUpdated(() => {
      refreshQuota();
      refreshContextUse();
    });
    const un4 = onOpenSession((id) => {
      const st = useApp.getState();
      if (id && st.sessions[id]) st.openInWorkspace(id);
      else st.navigate({ name: "workspace" });
    });
    const timer = window.setInterval(refreshQuota, 60_000);
    return () => {
      void un.then((f) => f());
      void un2.then((f) => f());
      void un3.then((f) => f());
      void un4.then((f) => f());
      unSub();
      window.clearInterval(timer);
    };
  }, [boot, upsertSession]);

  if (!isTauri) {
    return (
      <div className="flex h-full items-center justify-center p-8 text-center text-sm text-fg-muted">
        {t("layout.desktopOnlyBefore")}<code className="mx-1">npm run tauri dev</code>{t("layout.desktopOnlyAfter")}
      </div>
    );
  }
  if (!booted) {
    return <div className="flex h-full items-center justify-center"><Spinner className="size-5" /></div>;
  }
  if (bootError) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-8 text-center">
        <AlertOctagon className="size-6 text-danger" />
        <div className="text-sm font-medium">{t("layout.bootError")}</div>
        <div className="selectable max-w-lg text-xs text-fg-muted">{bootError}</div>
        <Button onClick={() => void boot()}>{t("layout.retry")}</Button>
      </div>
    );
  }
  // The workspace stays mounted so terminals keep their state while navigating.
  const inWorkspace = route.name === "workspace";
  return (
    <TooltipProvider>
      <div className="flex h-full">
        <Sidebar />
        <main className="relative min-w-0 flex-1">
          <div className={inWorkspace ? "h-full" : "hidden"}><WorkspacePage /></div>
          {!inWorkspace && <Page />}
        </main>
        {inWorkspace && <RightPanel />}
      </div>
      <NewSessionDialog />
      <QuitDialog />
      <Palette />
      <Toaster />
      {/* Mounted once settings are loaded: document language + native texts (B.9). */}
      <LanguageSync />
      <UpdateBanner />
      <OverlapWatcher />
    </TooltipProvider>
  );
}



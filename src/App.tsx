import { AnimatePresence, motion } from "framer-motion";
import { AlertOctagon, CheckCircle2, Info, X } from "lucide-react";
import { useEffect, useState } from "react";
import { RightPanel } from "./components/layout/RightPanel";
import { Sidebar } from "./components/layout/Sidebar";
import { NewSessionDialog } from "./components/sessions/NewSessionDialog";
import { Button, Dialog, Spinner, TooltipProvider } from "./components/ui";
import { api, isTauri, onQuitRequested, onSessionUpdated } from "./lib/api";
import { AnalyticsPage } from "./pages/Analytics";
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
import { useApp } from "./stores/app";

function Toaster() {
  const { toasts, dismissToast } = useApp();
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-80 flex-col gap-2">
      <AnimatePresence>
        {toasts.map((t) => (
          <motion.div
            key={t.id}
            initial={{ opacity: 0, y: 8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 20 }}
            transition={{ duration: 0.16 }}
            className="pointer-events-auto flex items-start gap-2.5 rounded-lg border border-border-strong bg-panel p-3 shadow-2xl"
            role="status"
          >
            {t.kind === "error" ? <AlertOctagon className="mt-0.5 size-4 shrink-0 text-danger" /> : t.kind === "success" ? <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-success" /> : <Info className="mt-0.5 size-4 shrink-0 text-info" />}
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-medium">{t.title}</div>
              {t.body && <div className="selectable mt-0.5 break-words text-xs text-fg-muted">{t.body}</div>}
            </div>
            <button aria-label="Dismiss" onClick={() => dismissToast(t.id)} className="text-fg-subtle hover:text-fg">
              <X className="size-3.5" />
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

/** Explicit Hide / Quit choice. Quit stops sessions; they remain resumable through their provider. */
function QuitDialog() {
  const sessions = useApp((s) => s.sessions);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const running = Object.values(sessions).filter((s) => s.live);
  useEffect(() => {
    if (!isTauri) return;
    const un = onQuitRequested(() => setOpen(true));
    return () => void un.then((f) => f());
  }, []);
  return (
    <Dialog
      open={open}
      onOpenChange={setOpen}
      title="Quit DevCorePilot?"
      width="max-w-md"
      footer={
        <>
          <Button variant="ghost" onClick={() => setOpen(false)}>Cancel</Button>
          <Button onClick={async () => { setOpen(false); await api.appHide(); }}>Hide to tray</Button>
          <Button variant="danger" loading={busy} onClick={async () => { setBusy(true); await api.appQuit(); }}>
            {running.length ? `Stop ${running.length} session${running.length > 1 ? "s" : ""} & quit` : "Quit"}
          </Button>
        </>
      }
    >
      <div className="text-[13px] text-fg-muted">
        {running.length > 0 ? (
          <>
            <b className="text-fg">{running.length} session{running.length > 1 ? "s are" : " is"} running.</b> Quitting stops their processes. Their
            metadata is saved and conversations can be resumed through the provider later. Hide keeps them running in the background.
          </>
        ) : (
          "No session is running."
        )}
      </div>
    </Dialog>
  );
}

function useShortcuts() {
  const { openNewSession, toggleSidebar, toggleRightPanel, setLayout, navigate } = useApp();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (!mod || e.shiftKey || e.altKey) return;
      const k = e.key.toLowerCase();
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
    case "settings": return <SettingsPage />;
    case "recovery": return <RecoveryPage />;
  }
}

export default function App() {
  const { booted, bootError, boot, upsertSession, route } = useApp();
  useShortcuts();

  useEffect(() => {
    if (!isTauri) return;
    void boot();
    const un = onSessionUpdated((s) => upsertSession({ ...s, live: s.pid != null && !s.endedAt }));
    return () => void un.then((f) => f());
  }, [boot, upsertSession]);

  if (!isTauri) {
    return (
      <div className="flex h-full items-center justify-center p-8 text-center text-sm text-fg-muted">
        DevCorePilot must run inside its desktop shell (<code className="mx-1">npm run tauri dev</code>).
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
        <div className="text-sm font-medium">DevCorePilot could not start</div>
        <div className="selectable max-w-lg text-xs text-fg-muted">{bootError}</div>
        <Button onClick={() => void boot()}>Retry</Button>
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
      <Toaster />
    </TooltipProvider>
  );
}



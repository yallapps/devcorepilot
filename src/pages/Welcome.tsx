import { motion } from "framer-motion";
import { CheckCircle2, FolderPlus, Loader2, Rocket, XCircle } from "lucide-react";
import { ProviderMark } from "../components/badges";
import { Button, Card } from "../components/ui";
import { useT } from "../i18n";
import { AGENTS, providerMeta } from "../lib/utils";
import { useApp } from "../stores/app";
import { pickAndAddProject } from "./Projects";

function Step({ n, title, done, children }: { n: number; title: string; done: boolean; children: React.ReactNode }) {
  return (
    <Card className="p-5">
      <div className="mb-3 flex items-center gap-3">
        <span className={`flex size-6 items-center justify-center rounded-full text-xs font-semibold ${done ? "bg-success/15 text-success" : "bg-accent-soft text-accent"}`}>
          {done ? <CheckCircle2 className="size-4" /> : n}
        </span>
        <span className="text-[14px] font-semibold">{title}</span>
      </div>
      {children}
    </Card>
  );
}

export function WelcomePage() {
  const t = useT();
  const { detections, detecting, projects, navigate, openNewSession, setSetting } = useApp();
  const anyInstalled = AGENTS.some((p) => detections[p]?.installed);
  const finish = (then: () => void) => {
    void setSetting("onboarding.completed", true);
    then();
  };
  return (
    <div className="h-full overflow-y-auto">
      <motion.div initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} transition={{ duration: 0.25 }} className="mx-auto max-w-2xl px-6 py-14">
        <div className="mb-8">
          <div className="mb-4 flex size-10 items-center justify-center rounded-xl bg-accent text-base font-bold text-white shadow-lg">D</div>
          <h1 className="text-2xl font-semibold tracking-tight">{t("settings.welcome.title")}</h1>
          <p className="mt-1 text-[14px] text-fg-muted">{t("settings.welcome.tagline")}</p>
        </div>
        <div className="space-y-3">
          <Step n={1} title={t("settings.welcome.step1")} done={anyInstalled}>
            <div className="space-y-2">
              {AGENTS.map((p) => {
                const d = detections[p];
                return (
                  <div key={p} className="flex items-center gap-3 rounded-md border border-border bg-bg-subtle px-3 py-2">
                    <ProviderMark provider={p} size={22} />
                    <div className="min-w-0 flex-1">
                      <div className="text-[13px] font-medium">{providerMeta[p].label}</div>
                      <div className="truncate text-[11px] text-fg-subtle">{d == null ? t("common.detecting") : d.installed ? `v${d.version} · ${d.path}` : d.error}</div>
                    </div>
                    {d == null || detecting ? <Loader2 className="size-4 animate-spin text-fg-subtle" /> : d.installed ? <CheckCircle2 className="size-4 text-success" /> : (
                      <Button size="sm" onClick={() => navigate({ name: "provider", id: p })}><XCircle /> {t("settings.welcome.configure")}</Button>
                    )}
                  </div>
                );
              })}
            </div>
          </Step>
          <Step n={2} title={t("settings.welcome.step2")} done={projects.length > 0}>
            {projects.length > 0 ? (
              <div className="text-xs text-fg-muted">{projects[0].name} — {projects[0].path}</div>
            ) : (
              <Button onClick={() => void pickAndAddProject()}><FolderPlus /> {t("settings.welcome.chooseFolder")}</Button>
            )}
          </Step>
          <Step n={3} title={t("settings.welcome.step3")} done={false}>
            <div className="flex gap-2">
              <Button variant="primary" disabled={!anyInstalled || projects.length === 0} onClick={() => finish(() => openNewSession({ projectId: projects[0]?.id }))}>
                <Rocket /> {t("settings.welcome.launch")}
              </Button>
              <Button variant="ghost" onClick={() => finish(() => navigate({ name: "dashboard" }))}>{t("settings.welcome.skip")}</Button>
            </div>
          </Step>
        </div>
      </motion.div>
    </div>
  );
}

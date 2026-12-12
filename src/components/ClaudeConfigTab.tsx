import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Code2, FolderOpen } from "lucide-react";
import { useEffect, useState } from "react";
import { useT } from "../i18n";
import { api, errorMessage } from "../lib/api";
import type { ClaudeConfig, Project } from "../lib/types";
import { useApp } from "../stores/app";
import { useEditors } from "./sessions/SessionActions";
import { Card, IconButton, Spinner } from "./ui";

/** Joins a project folder and a relative path with the folder's own separator. */
function abs(project: Project, rel: string): string {
  const sep = project.path.includes("\\") ? "\\" : "/";
  return project.path.replace(/[\\/]+$/, "") + sep + rel.split("/").join(sep);
}

/**
 * Claude Code configuration of a project (point 7): memory files, commands, skills, subagents,
 * MCP servers (names and transport only) and settings files, from their documented locations.
 */
export function ClaudeConfigTab({ project }: { project: Project }) {
  const t = useT();
  const toast = useApp((s) => s.toast);
  const editors = useEditors();
  const [cfg, setCfg] = useState<ClaudeConfig | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    setCfg(null);
    api.projectClaudeConfig(project.id).then(setCfg, (e) => setError(errorMessage(e)));
  }, [project.id]);

  const open = (rel: string) => {
    const ed = editors[0];
    const path = abs(project, rel);
    if (!ed) return void revealItemInDir(path).catch(() => {});
    void api.openInEditor(ed.id, path).catch((e) => toast({ kind: "error", title: t("sessions.act.cannotOpenEditor", { name: ed.label }), body: errorMessage(e) }));
  };
  const actions = (rel: string) => (
    <span className="flex shrink-0 gap-0.5">
      {editors[0] && (
        <IconButton label={t("sessions.act.openInEditor", { name: editors[0].label })} onClick={() => open(rel)}>
          <Code2 />
        </IconButton>
      )}
      <IconButton label={t("pages.claude.reveal")} onClick={() => void revealItemInDir(abs(project, rel)).catch(() => {})}>
        <FolderOpen />
      </IconButton>
    </span>
  );

  if (error) return <p className="text-xs text-danger">{error}</p>;
  if (!cfg) return <Spinner />;

  const section = (title: string, hint: string, empty: string, rows: React.ReactNode[]) => (
    <Card className="p-4">
      <div className="mb-2 flex items-baseline justify-between gap-2">
        <h3 className="text-[13px] font-semibold">{title}</h3>
        <span className="text-[11px] text-fg-subtle">{hint}</span>
      </div>
      {rows.length === 0 ? <p className="text-xs text-fg-subtle">{empty}</p> : <ul className="divide-y divide-border">{rows}</ul>}
    </Card>
  );
  const row = (key: string, name: string, sub: string | null, rel: string | null) => (
    <li key={key} className="flex items-center gap-3 py-1.5">
      <div className="min-w-0 flex-1">
        <div className="truncate font-mono text-xs text-fg">{name}</div>
        {sub && <div className="truncate text-[11px] text-fg-subtle" title={sub}>{sub}</div>}
      </div>
      {rel && actions(rel)}
    </li>
  );

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      {section(
        t("pages.claude.memory"),
        "CLAUDE.md",
        t("pages.claude.noMemory"),
        cfg.memoryFiles.map((f) => row(f.path, f.path, t("pages.claude.bytes", { n: f.bytes }), f.path)),
      )}
      {section(
        t("pages.claude.mcp"),
        ".mcp.json",
        t("pages.claude.noMcp"),
        cfg.mcpServers.map((m) => row(m.name, m.name, m.transport, null)),
      )}
      {section(
        t("pages.claude.commands"),
        ".claude/commands",
        t("pages.claude.none"),
        cfg.commands.map((c) => row(c.path, "/" + c.name, c.description, c.path)),
      )}
      {section(
        t("pages.claude.skills"),
        ".claude/skills",
        t("pages.claude.none"),
        cfg.skills.map((c) => row(c.path, c.name, c.description, c.path)),
      )}
      {section(
        t("pages.claude.agents"),
        ".claude/agents",
        t("pages.claude.none"),
        cfg.agents.map((c) => row(c.path, c.name, c.description, c.path)),
      )}
      {section(
        t("pages.claude.settings"),
        ".claude/",
        t("pages.claude.none"),
        cfg.settingsFiles.map((f) => row(f.path, f.path, t("pages.claude.bytes", { n: f.bytes }), f.path)),
      )}
      <p className="text-[11px] text-fg-subtle lg:col-span-2">
        {t("pages.claude.user", { commands: cfg.user.commands, skills: cfg.user.skills, agents: cfg.user.agents })}
        {cfg.user.memoryFile ? ` ${t("pages.claude.userMemory")}` : ""} {t("pages.claude.footer")}
      </p>
    </div>
  );
}

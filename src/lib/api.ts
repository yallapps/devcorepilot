// The only module that talks to the Rust backend.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppInfo,
  CodexHooksStatus,
  SecretInfo,
  ShellInfo,
  Commit,
  MergeInfo,
  OverlapReport,
  MergeOutcome,
  WorktreeRemoved,
  CreateSessionRequest,
  GitOverview,
  MemoryEntry,
  MemoryKind,
  Project,
  PromptTemplate,
  ProviderConfig,
  ProviderDetection,
  ProviderEntry,
  QueueItem,
  Session,
  SessionEvent,
  SessionFilter,
  BroadcastResult,
  EditorInfo,
  ScheduledPrompt,
  SearchHit,
  SessionColor,
  SessionGroup,
  SessionTemplate,
  ExternalSession,
  ProviderId,
  AiMemory,
  AiMemoryItem,
  AiMemoryStatus,
  BackfillProgress,
  MemoryPreview,
  QuotaView,
  UsageReport,
  UsageSummary,
  Conversation,
  ClaudeConfig,
} from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

export const api = {
  // app
  appInfo: () => call<AppInfo>("app_info"),
  appQuit: (stopSessions = true) => call<void>("app_quit", { stopSessions }),
  autostartGet: () => call<boolean>("autostart_get"),
  autostartSet: (enabled: boolean) => call<boolean>("autostart_set", { enabled }),
  appHide: () => call<void>("app_hide"),
  dbBackup: (targetDir: string) => call<string>("db_backup", { targetDir }),
  settingsGet: () => call<Record<string, unknown>>("settings_get"),
  settingSet: (key: string, value: unknown) => call<void>("setting_set", { key, value }),

  // providers
  providersList: () => call<ProviderEntry[]>("providers_list"),
  providersDetect: () => call<ProviderDetection[]>("providers_detect"),
  providerConfigSet: (config: ProviderConfig) => call<ProviderConfig>("provider_config_set", { config }),

  // projects
  projectsList: () => call<Project[]>("projects_list"),
  projectAdd: (path: string, name?: string) => call<Project>("project_add", { path, name }),
  projectUpdate: (id: string, patch: { name?: string; instructions?: string }) =>
    call<Project>("project_update", { id, ...patch }),
  projectRemove: (id: string) => call<void>("project_remove", { id }),

  // sessions
  sessionsList: (filter?: SessionFilter) => call<Session[]>("sessions_list", { filter }),
  sessionGet: (id: string) => call<Session>("session_get", { id }),
  sessionCreate: (request: CreateSessionRequest) => call<Session>("session_create", { request }),
  sessionResume: (id: string, cols?: number, rows?: number) => call<Session>("session_resume", { id, cols, rows }),
  sessionStop: (id: string) => call<void>("session_stop", { id }),
  sessionsStopAll: () => call<number>("sessions_stop_all"),
  sessionKillOrphan: (id: string) => call<void>("session_kill_orphan", { id }),
  /** Last terminal output saved on disk (raw bytes), for read-only replay of ended sessions. */
  sessionSavedScrollback: (id: string) => call<ArrayBuffer>("session_saved_scrollback", { id }),
  sessionRename: (id: string, name: string) => call<void>("session_rename", { id, name }),
  sessionArchive: (id: string, archived: boolean) => call<void>("session_archive", { id, archived }),
  sessionDelete: (id: string) => call<void>("session_delete", { id }),
  sessionEvents: (id?: string, limit?: number) => call<SessionEvent[]>("session_events", { id, limit }),
  projectClaudeConfig: (id: string) => call<ClaudeConfig>("project_claude_config", { id }),
  sessionsSubagents: () => call<Record<string, string[]>>("sessions_subagents"),
  sessionConversation: (id: string, full = false) => call<Conversation>("session_conversation", { id, full }),
  externalConversation: (provider: ProviderId, providerSessionId: string) =>
    call<Conversation>("external_conversation", { provider, providerSessionId }),
  sessionSubmitPrompt: (id: string, text: string) => call<void>("session_submit_prompt", { id, text }),

  // terminal
  terminalAttach: (id: string, onData: (bytes: Uint8Array) => void) => {
    const channel = new Channel<ArrayBuffer | number[]>();
    channel.onmessage = (msg) => onData(msg instanceof ArrayBuffer ? new Uint8Array(msg) : new Uint8Array(msg));
    return call<number>("terminal_attach", { id, channel });
  },
  terminalDetach: (id: string, subscription: number) => call<void>("terminal_detach", { id, subscription }),
  terminalWrite: (id: string, data: string) => call<void>("terminal_write", { id, data }),
  terminalResize: (id: string, cols: number, rows: number) => call<void>("terminal_resize", { id, cols, rows }),

  // git
  gitOverview: (projectId: string, worktree?: string) => call<GitOverview>("git_overview", { projectId, worktree }),
  gitDiff: (projectId: string, file: string | undefined, staged: boolean, worktree?: string) =>
    call<string>("git_diff", { projectId, worktree, file, staged }),
  gitLog: (projectId: string, limit = 50, worktree?: string) => call<Commit[]>("git_log", { projectId, worktree, limit }),
  gitCheckout: (projectId: string, branch: string, worktree?: string) =>
    call<void>("git_checkout", { projectId, worktree, branch }),
  gitWorktreeAdd: (projectId: string, branch: string, createBranch: boolean, base?: string) =>
    call<string>("git_worktree_add", { projectId, branch, createBranch, base }),
  gitWorktreeRemove: (projectId: string, path: string, deleteBranch = false) =>
    call<WorktreeRemoved>("git_worktree_remove", { projectId, path, deleteBranch }),
  codexHooksStatus: () => call<CodexHooksStatus>("codex_hooks_status"),
  codexHooksInstall: () => call<CodexHooksStatus>("codex_hooks_install"),
  codexHooksUninstall: () => call<CodexHooksStatus>("codex_hooks_uninstall"),
  shellsList: () => call<ShellInfo[]>("shells_list"),
  secretsList: () => call<SecretInfo[]>("secrets_list"),
  secretSave: (projectId: string | null, name: string, value: string, note?: string) =>
    call<SecretInfo>("secret_save", { projectId, name, value, note }),
  secretDelete: (id: string) => call<void>("secret_delete", { id }),
  gitStage: (projectId: string, paths: string[], staged: boolean, worktree?: string) =>
    call<void>("git_stage", { projectId, worktree, paths, staged }),
  gitCommit: (projectId: string, message: string, worktree?: string) => call<string>("git_commit", { projectId, worktree, message }),
  gitDiscard: (projectId: string, file: string, worktree?: string) => call<void>("git_discard", { projectId, worktree, file }),
  gitMergeInfo: (projectId: string, worktree: string) => call<MergeInfo>("git_merge_info", { projectId, worktree }),
  gitOverlaps: (projectId: string) => call<OverlapReport>("git_overlaps", { projectId }),
  gitMerge: (projectId: string, worktree: string, branch: string, base: string) =>
    call<MergeOutcome>("git_merge", { projectId, worktree, branch, base }),

  // prompt library
  promptsList: () => call<PromptTemplate[]>("prompts_list"),
  promptSave: (prompt: Partial<PromptTemplate> & { title: string; body: string }) =>
    call<PromptTemplate>("prompt_save", { prompt }),
  promptDelete: (id: string) => call<void>("prompt_delete", { id }),

  // prompt queue
  queueList: (sessionId: string) => call<QueueItem[]>("queue_list", { sessionId }),
  queueAdd: (sessionId: string, body: string) => call<QueueItem>("queue_add", { sessionId, body }),
  queueUpdate: (id: string, body: string) => call<void>("queue_update", { id, body }),
  queueRemove: (id: string) => call<void>("queue_remove", { id }),
  queueReorder: (sessionId: string, orderedIds: string[]) => call<void>("queue_reorder", { sessionId, orderedIds }),
  queueSendNext: (sessionId: string) => call<QueueItem | null>("queue_send_next", { sessionId }),

  // project memory
  memoryList: (projectId: string) => call<MemoryEntry[]>("memory_list", { projectId }),
  memorySave: (entry: { id?: string; projectId: string; kind: MemoryKind; title: string; body: string }) =>
    call<MemoryEntry>("memory_save", { entry }),
  memoryDelete: (id: string) => call<void>("memory_delete", { id }),
  memoryExport: (projectId: string) => call<string>("memory_export", { projectId }),
  memoryExportFile: (projectId: string, path: string) => call<void>("memory_export_file", { projectId, path }),

  // handoff & analytics
  handoffDraft: (sessionId: string) => call<string>("handoff_draft", { sessionId }),
  usageSummary: (days: number) => call<UsageSummary>("usage_summary", { days }),
  usageReport: (days: number) => call<UsageReport>("usage_report", { days }),
  usageQuota: () => call<QuotaView>("usage_quota"),

  // organization
  groupsList: () => call<SessionGroup[]>("groups_list"),
  groupCreate: (name: string, parentId?: string | null, color?: SessionColor | null) =>
    call<SessionGroup>("group_create", { name, parentId: parentId ?? null, color: color ?? null }),
  groupUpdate: (id: string, patch: { name?: string; parentId?: string | null; color?: SessionColor | null }) =>
    call<SessionGroup>("group_update", { id, patch }),
  groupDelete: (id: string) => call<void>("group_delete", { id }),
  sessionSetGroup: (id: string, groupId: string | null) => call<Session>("session_set_group", { id, groupId }),
  sessionSetPinned: (id: string, pinned: boolean) => call<Session>("session_set_pinned", { id, pinned }),
  sessionSetColor: (id: string, color: SessionColor | null) => call<Session>("session_set_color", { id, color }),
  templatesList: () => call<SessionTemplate[]>("templates_list"),
  templateSave: (template: Omit<SessionTemplate, "id"> & { id?: string }) => call<SessionTemplate>("template_save", { template: { id: "", ...template } }),
  templateDelete: (id: string) => call<void>("template_delete", { id }),
  scheduleCreate: (sessionId: string, body: string, runAt: string, repeat: ScheduledPrompt["repeat"]) =>
    call<ScheduledPrompt>("schedule_create", { sessionId, body, runAt, repeat }),
  scheduleList: (sessionId?: string) => call<ScheduledPrompt[]>("schedule_list", { sessionId }),
  scheduleCancel: (id: string) => call<void>("schedule_cancel", { id }),
  globalSearch: (query: string, limit?: number) => call<SearchHit[]>("global_search", { query, limit }),
  sessionExportMarkdown: (id: string) => call<string>("session_export_markdown", { id }),
  sessionExportFile: (id: string, path: string) => call<void>("session_export_file", { id, path }),
  editorsList: () => call<EditorInfo[]>("editors_list"),
  openInEditor: (editor: EditorInfo["id"], path: string) => call<void>("open_in_editor", { editor, path }),
  /** Adds the prompt to each session's queue (never typed into a terminal unattended). */
  broadcastPrompt: (sessionIds: string[], text: string) => call<BroadcastResult[]>("broadcast_prompt", { sessionIds, text }),

  // sessions started outside DevCorePilot
  externalSessionsList: (limit?: number) => call<{ sessions: ExternalSession[]; warnings: string[] }>("external_sessions_list", { limit }),
  externalRunning: () => call<{ sessions: ExternalSession[]; warnings: string[] }>("external_running"),
  externalSessionOpen: (open: {
    provider: ProviderId;
    providerSessionId: string;
    cwd: string;
    name?: string;
    fork?: boolean;
    takeOver?: boolean;
    cols?: number;
    rows?: number;
  }) => call<Session>("external_session_open", { open }),

  // AI memory (opt-in, explicit consent)
  aiMemoryStatus: () => call<AiMemoryStatus>("ai_memory_status"),
  aiMemorySetEnabled: (enabled: boolean, consent: boolean) => call<AiMemoryStatus>("ai_memory_set_enabled", { enabled, consent }),
  aiMemoriesList: (filter?: { projectId?: string; cwd?: string; query?: string; limit?: number }) =>
    call<AiMemory[]>("ai_memories_list", { filter }),
  aiMemoryForSession: (sessionId: string) => call<AiMemory | null>("ai_memory_for_session", { sessionId }),
  aiMemoryUpdate: (id: string, patch: { title?: string; summary?: string; items?: AiMemoryItem[]; pinned?: boolean }) =>
    call<AiMemory>("ai_memory_update", { id, patch }),
  aiMemoryDelete: (id: string) => call<void>("ai_memory_delete", { id }),
  aiMemoryNote: (note: { projectId?: string; cwd?: string; title: string; summary: string; pinned?: boolean }) =>
    call<AiMemory>("ai_memory_note", { note }),
  aiMemoryMarkdown: (id: string) => call<string>("ai_memory_markdown", { id }),
  aiMemoryPreview: (cwd: string, projectId?: string) => call<MemoryPreview | null>("ai_memory_preview", { projectId, cwd }),
  aiMemorySummarize: (sessionId: string) => call<AiMemory>("ai_memory_summarize", { sessionId }),
  aiMemoryBackfill: (projectId?: string, limit?: number) => call<number>("ai_memory_backfill", { projectId, limit }),
};

export function onSessionUpdated(cb: (s: Omit<Session, "live">) => void): Promise<UnlistenFn> {
  return listen<Omit<Session, "live">>("session-updated", (e) => cb(e.payload));
}

export function onQuitRequested(cb: () => void): Promise<UnlistenFn> {
  return listen("quit-requested", () => cb());
}

/** A notification was clicked: open the session it is about (null for a general one). */
export function onOpenSession(cb: (sessionId: string | null) => void): Promise<UnlistenFn> {
  return listen<string | null>("open-session", (e) => cb(e.payload));
}

/** AI memories were created, edited or deleted. */
export function onMemoryUpdated(cb: () => void): Promise<UnlistenFn> {
  return listen("memory-updated", () => cb());
}

export function onMemoryBackfill(cb: (p: BackfillProgress) => void): Promise<UnlistenFn> {
  return listen<BackfillProgress>("memory-backfill", (e) => cb(e.payload));
}

/** New measured usage / quota data was recorded. */
export function onUsageUpdated(cb: () => void): Promise<UnlistenFn> {
  return listen("usage-updated", () => cb());
}

/** The session host connection was re-established: terminal views must re-attach. */
export function onSessionBackendChanged(cb: () => void): Promise<UnlistenFn> {
  return listen("session-backend-changed", () => cb());
}

// Mirrors of the Rust DTOs (src-tauri/src). Keep in sync.

export type ProviderId = "claude-code" | "codex" | "gemini" | "opencode" | "shell";
/** The coding agents (a "shell" session is a plain terminal). */
export type AgentId = Exclude<ProviderId, "shell">;

export type SessionStatus =
  | "starting"
  | "working"
  | "waiting_for_input"
  | "ready"
  | "stopped"
  | "failed"
  | "unknown";

export type Confidence = "measured" | "estimated";

export interface AppError {
  kind: string;
  message: string;
}

export interface AppInfo {
  version: string;
  platform: string;
  arch: string;
  dataDir: string;
  dbPath: string | null;
  schemaVersion: number;
  gitVersion: string | null;
  runningSessions: number;
  /** "detached-host": sessions survive Quit. "in-process": they stop with the app. */
  sessionBackend: "detached-host" | "in-process";
  backendNote: string | null;
}

export interface Project {
  id: string;
  name: string;
  path: string;
  instructions: string;
  color: string | null;
  createdAt: string;
  updatedAt: string;
  lastOpenedAt: string | null;
}

export interface Session {
  id: string;
  projectId: string | null;
  provider: ProviderId;
  name: string;
  cwd: string;
  providerSessionId: string | null;
  status: SessionStatus;
  statusConfidence: Confidence;
  pid: number | null;
  exitCode: number | null;
  lastMessage: string | null;
  worktreePath: string | null;
  archived: boolean;
  createdAt: string;
  startedAt: string | null;
  endedAt: string | null;
  lastActivityAt: string | null;
  groupId: string | null;
  pinned: boolean;
  color: SessionColor | null;
  /** Shell id of a terminal session (provider "shell"). */
  shell?: string | null;
  /** Claude Code options chosen for this session. */
  launchOptions?: LaunchOptions | null;
  /** Owned by this app instance with a live PTY. */
  live: boolean;
}

export type SessionColor = "red" | "orange" | "amber" | "green" | "teal" | "blue" | "violet" | "pink";

export interface SessionGroup {
  id: string;
  name: string;
  parentId: string | null;
  color: SessionColor | null;
  sortOrder: number;
}

/** Claude Code configuration of a project (documented locations; MCP names and transport only). */
export interface ClaudeConfigFile {
  path: string;
  bytes: number;
}
export interface ClaudeConfigItem {
  name: string;
  path: string;
  description: string | null;
}
export interface ClaudeConfig {
  memoryFiles: ClaudeConfigFile[];
  commands: ClaudeConfigItem[];
  skills: ClaudeConfigItem[];
  agents: ClaudeConfigItem[];
  mcpServers: { name: string; transport: string }[];
  settingsFiles: ClaudeConfigFile[];
  user: { commands: number; skills: number; agents: number; memoryFile: boolean };
}

/** One turn of a session's conversation. */
export interface ConversationTurn {
  prompt: string | null;
  /** Tools the agent used ("Edit — src/a.rs"). */
  tools: string[];
  answer: string | null;
  at: string | null;
}

export interface Conversation {
  turns: ConversationTurn[];
  /** "events": measured from documented events; "transcript": Claude's file, estimated. */
  source: "events" | "transcript";
  measured: boolean;
  transcriptAvailable: boolean;
  truncated: boolean;
}

/** Claude Code options chosen for one session (documented options), reused on resume. */
export interface LaunchOptions {
  model: string | null;
  effort: string | null;
  permissionMode: string | null;
  addDirs: string[];
}

export interface SessionTemplate {
  id: string;
  name: string;
  provider: ProviderId;
  projectId: string | null;
  sessionName: string | null;
  initialPrompt: string | null;
  groupId: string | null;
  launch?: LaunchOptions | null;
}

export interface ScheduledPrompt {
  id: string;
  sessionId: string;
  body: string;
  nextRunAt: string;
  repeat: "once" | "daily" | "weekdays";
  status: "pending" | "sent" | "missed" | "cancelled";
  lastRunAt: string | null;
  lastResult: string | null;
}

export interface SearchHit {
  kind: "session" | "memory";
  id: string;
  title: string;
  /** Matched words are wrapped in [ ]. */
  snippet: string;
  sessionId: string | null;
  provider: ProviderId | null;
  updatedAt: string | null;
}

export interface EditorInfo {
  id: "vscode" | "cursor" | "windsurf" | "zed";
  label: string;
  path: string;
}

export interface BroadcastResult {
  sessionId: string;
  outcome: "queued" | "refused";
  message: string | null;
}

export interface SessionEvent {
  id: number;
  sessionId: string;
  kind: string;
  detail: string | null;
  createdAt: string;
}

export interface SessionFilter {
  projectId?: string;
  provider?: ProviderId;
  statuses?: SessionStatus[];
  query?: string;
  includeArchived?: boolean;
  limit?: number;
}

export interface CreateSessionRequest {
  provider: ProviderId;
  projectId?: string;
  cwd?: string;
  name?: string;
  worktreePath?: string;
  initialPrompt?: string;
  cols?: number;
  rows?: number;
  /** Offer the AI memory of the project (default yes when AI memory is on). */
  includeMemory?: boolean;
  /** Shell id for a terminal session (provider "shell"). */
  shell?: string;
  /** Claude Code options (model, effort, permission mode, extra folders). */
  launch?: LaunchOptions;
}

export interface AgentCapabilities {
  preassignedSessionId: boolean;
  resume: boolean;
  forkOnResume: boolean;
  preciseStatus: boolean;
  turnCompleteEvent: boolean;
  permissionRequestEvent: boolean;
}

export interface ProviderInfo {
  id: ProviderId;
  displayName: string;
  executableName: string;
  docsUrl: string;
  installInstructions: { platform: string; command: string }[];
  capabilities: AgentCapabilities;
}

export interface ProviderConfig {
  provider: ProviderId;
  customPath: string | null;
  extraArgs: string[];
  enabled: boolean;
}

export interface ProviderEntry {
  info: ProviderInfo;
  config: ProviderConfig;
}

export interface ProviderDetection {
  provider: ProviderId;
  installed: boolean;
  path: string | null;
  source: "custom" | "path" | "known-location" | null;
  version: string | null;
  error: string | null;
  authConfigured: boolean | null;
}

export interface FileChange {
  path: string;
  origPath: string | null;
  staged: string;
  unstaged: string;
  kind: "modified" | "added" | "deleted" | "renamed" | "untracked" | "conflicted" | "typechange";
}

export interface GitStatus {
  branch: string | null;
  head: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  files: FileChange[];
  clean: boolean;
}

export interface Branch {
  name: string;
  current: boolean;
}

export interface Worktree {
  path: string;
  head: string | null;
  branch: string | null;
  isMain: boolean;
  locked: boolean;
  prunable: boolean;
}

export interface GitOverview {
  isRepo: boolean;
  status: GitStatus | null;
  branches: Branch[];
  worktrees: Worktree[];
}

export interface Commit {
  hash: string;
  short: string;
  author: string;
  date: string;
  subject: string;
}

/** What merging a worktree branch into its base would do, as reported by git (A.6). */
export interface MergeInfo {
  branch: string;
  base: string;
  ahead: number;
  behind: number;
  commits: Commit[];
  stat: string;
  worktreeClean: boolean;
  worktreeUntracked: number;
  mainPath: string;
  mainBranch: string | null;
  mainClean: boolean;
  blockers: string[];
  /** Files git predicts as conflicting for this merge (git merge-tree); null when git cannot tell. */
  predictedConflicts: string[] | null;
}

/** One working folder of a pair that changed the same files (B.3). */
export interface OverlapSide {
  path: string;
  branch: string | null;
  isMain: boolean;
  /** Shared files not committed yet in this folder (not covered by the conflict prediction). */
  uncommitted: string[];
}

export interface Overlap {
  a: OverlapSide;
  b: OverlapSide;
  shared: string[];
  sharedTotal: number;
  /** Predicted by git from the two folders' commits; null when this git cannot tell. */
  conflicts: string[] | null;
}

export interface OverlapReport {
  folders: string[];
  skipped: number;
  overlaps: Overlap[];
}

export type MergeOutcome =
  | { result: "merged"; hash: string }
  | { result: "conflict"; files: string[]; message: string };

export interface WorktreeRemoved {
  branchDeleted: boolean;
  branchMessage: string | null;
}

export interface PromptTemplate {
  id: string;
  title: string;
  body: string;
  category: string;
  favorite: boolean;
  projectId: string | null;
  tags: string[];
  createdAt: string;
  updatedAt: string;
}

export interface QueueItem {
  id: string;
  sessionId: string;
  body: string;
  position: number;
  status: "pending" | "sent" | "cancelled";
  createdAt: string;
  sentAt: string | null;
  /** Delivered at the end of a turn through the documented Claude Stop hook (TD-023). */
  autoDeliver: boolean;
}

export type MemoryKind = "architecture" | "convention" | "decision" | "dependency" | "issue" | "instruction";

export interface MemoryEntry {
  id: string;
  projectId: string;
  kind: MemoryKind;
  title: string;
  body: string;
  createdAt: string;
  updatedAt: string;
}

export interface UsageSummary {
  totalSessions: number;
  runningSessions: number;
  totalDurationSecs: number;
  byProvider: { provider: ProviderId; sessions: number; durationSecs: number; failed: number }[];
  byDay: { day: string; provider: ProviderId; sessions: number; durationSecs: number }[];
  byProject: { projectId: string | null; projectName: string | null; sessions: number; durationSecs: number }[];
}

/** A provider quota window, as reported by the provider (measured). */
export interface QuotaWindow {
  usedPercentage: number;
  /** Unix epoch seconds. */
  resetsAt: number;
}

export interface QuotaView {
  fiveHour: QuotaWindow | null;
  sevenDay: QuotaWindow | null;
  sampledAt: string | null;
  sessionId: string | null;
  source: string;
  ceiling: number | null;
  paused: boolean;
}

export interface CostBucket {
  key: string;
  label: string;
  /** Client-side estimate at list price (Claude status line), never a billed amount. */
  costUsd: number;
}

export interface SessionUsage {
  sessionId: string;
  name: string;
  provider: ProviderId;
  projectName: string | null;
  model: string | null;
  costUsd: number;
  ctxUsedPct: number | null;
  ctxInputTokens: number | null;
  ctxSize: number | null;
  lastSampleAt: string;
}

export type AiMemoryKind = "decision" | "correction" | "task" | "discovery" | "preference";

export interface AiMemoryItem {
  kind: AiMemoryKind;
  text: string;
  done: boolean;
}

/** A session summary produced by the provider CLI (opt-in), or a note written by the user. */
export interface AiMemory {
  id: string;
  sessionId: string | null;
  sessionName: string | null;
  projectId: string | null;
  projectName: string | null;
  cwd: string;
  provider: ProviderId | null;
  title: string;
  summary: string;
  items: AiMemoryItem[];
  model: string | null;
  source: "ai" | "user";
  pinned: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface AiMemoryStatus {
  enabled: boolean;
  consentAt: string | null;
  auto: boolean;
  inject: boolean;
  mcp: boolean;
  count: number;
  pendingBackfill: number;
}

export interface MemoryPreview {
  text: string;
  count: number;
}

export interface BackfillProgress {
  done: number;
  total: number;
  failed: number;
  finished: boolean;
  stoppedReason: string | null;
}

/** A conversation started outside DevCorePilot (Lot A.5). */
export interface ExternalSession {
  provider: ProviderId;
  providerSessionId: string;
  cwd: string | null;
  title: string | null;
  firstPrompt: string | null;
  updatedAt: string | null;
  /** Running right now elsewhere (Claude: `claude agents --json`). */
  active: boolean;
  pid: number | null;
  kind: string | null;
  status: string | null;
  /**
   * "documented" = CLI output; "best-effort" = read from the provider's files; "process" = seen in
   * the operating system's process list (running, status unknown).
   */
  confidence: "documented" | "best-effort" | "process";
  source: string;
  projectId: string | null;
  /** Program that started it (Claude Sessions Manager, Windows Terminal, PowerShell…), from the process list. */
  launcher: string | null;
}

export interface UsageReport {
  totalCostUsd: number;
  byDay: CostBucket[];
  byProject: CostBucket[];
  byModel: CostBucket[];
  sessions: SessionUsage[];
  sessionsWithoutData: number;
}

/** DevCorePilot's opt-in Codex hooks in ~/.codex/hooks.json (TD-025). */
export interface CodexHooksStatus {
  path: string;
  installed: boolean;
  outdated: boolean;
  otherHooks: number;
  unreadable: boolean;
}

/** A vault secret: name and scope only — the value stays in the OS keychain (A.8). */
export interface SecretInfo {
  id: string;
  projectId: string | null;
  name: string;
  note: string | null;
  createdAt: string;
  updatedAt: string;
}

/** A shell installed on this computer (B.5). */
export interface ShellInfo {
  id: string;
  label: string;
  program: string;
  args: string[];
  default: boolean;
}

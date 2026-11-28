// Clipboard through the native Tauri plugin (navigator.clipboard is unreliable in WebViews).
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";

/** The Windows clipboard can be briefly held open by another application: retry a few times. */
async function withRetry<T>(op: () => Promise<T>, attempts = 5, delayMs = 60): Promise<T> {
  let last: unknown;
  for (let i = 0; i < attempts; i++) {
    try {
      return await op();
    } catch (e) {
      last = e;
      await new Promise((r) => setTimeout(r, delayMs * (i + 1)));
    }
  }
  throw last;
}

export async function copyText(text: string): Promise<void> {
  if (!text) return;
  try {
    await withRetry(() => writeText(text));
  } catch {
    await navigator.clipboard.writeText(text);
  }
}

export async function pasteText(): Promise<string> {
  try {
    return (await withRetry(() => readText())) ?? "";
  } catch {
    return (await navigator.clipboard.readText().catch(() => "")) ?? "";
  }
}

export type ClipboardAction = "copy" | "paste" | "none";

/**
 * Terminal clipboard shortcuts (Windows Terminal / VS Code conventions):
 * - Ctrl/Cmd+Shift+C, Ctrl+Insert, Cmd+C: copy the selection
 * - Ctrl+C: copy only when text is selected — otherwise it stays an interrupt (SIGINT) for the agent
 * - Ctrl/Cmd+V, Ctrl/Cmd+Shift+V, Shift+Insert: paste
 */
export function terminalClipboardAction(
  e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">,
  hasSelection: boolean,
): ClipboardAction {
  if (e.altKey) return "none";
  const key = e.key.toLowerCase();
  const mod = e.ctrlKey || e.metaKey;
  if (key === "insert" && e.shiftKey && !mod) return "paste";
  if (key === "insert" && e.ctrlKey && !e.shiftKey) return hasSelection ? "copy" : "none";
  if (!mod) return "none";
  if (key === "v") return "paste";
  if (key === "c") {
    if (e.shiftKey || e.metaKey) return "copy";
    return hasSelection ? "copy" : "none";
  }
  return "none";
}

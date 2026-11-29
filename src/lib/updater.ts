// Signed automatic updates (R.1).
//
// - Checking contacts github.com, so it happens automatically only after the user agreed
//   (`updates.auto`, asked once); "Check now" is always available as an explicit action.
// - An update is downloaded in the background and verified by the updater plugin (signature with
//   the project's public key, signed version required). It is installed only when the user clicks
//   "Restart to update", and never while an agent is working.
// - With the detached session host, sessions keep running during the update and are re-attached.
import { create } from "zustand";
import { tr } from "../i18n";
import { errorMessage, isTauri } from "./api";

export const AUTO_SETTING = "updates.auto";
const FIRST_CHECK_DELAY = 20_000;
const CHECK_EVERY = 12 * 60 * 60 * 1000;

type Pending = { version: string; notes?: string; install: () => Promise<void> };

export type UpdaterState = {
  status: "idle" | "checking" | "downloading" | "ready" | "up-to-date" | "error" | "installing";
  progress: number | null;
  pending: Pending | null;
  error: string | null;
  lastChecked: number | null;
  dismissed: boolean;
};

export const useUpdater = create<UpdaterState>(() => ({
  status: "idle",
  progress: null,
  pending: null,
  error: null,
  lastChecked: null,
  dismissed: false,
}));

let busy = false;

/** Check, then download in the background. `manual` reports "up to date" and errors. */
export async function checkForUpdate(manual: boolean): Promise<void> {
  if (!isTauri || busy || useUpdater.getState().pending) return;
  busy = true;
  useUpdater.setState({ status: "checking", error: null });
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const update = await check();
    useUpdater.setState({ lastChecked: Date.now() });
    if (!update) {
      useUpdater.setState({ status: manual ? "up-to-date" : "idle" });
      return;
    }
    let total = 0;
    let done = 0;
    useUpdater.setState({ status: "downloading", progress: 0 });
    await update.download((e) => {
      if (e.event === "Started") total = e.data.contentLength ?? 0;
      else if (e.event === "Progress") {
        done += e.data.chunkLength;
        useUpdater.setState({ progress: total ? Math.min(1, done / total) : null });
      }
    });
    useUpdater.setState({
      status: "ready",
      progress: null,
      dismissed: false,
      pending: { version: update.version, notes: update.body, install: () => update.install() },
    });
  } catch (e) {
    // A background check that fails (offline, no release yet) stays silent.
    useUpdater.setState({ status: manual ? "error" : "idle", error: manual ? errorMessage(e) : null, progress: null });
  } finally {
    busy = false;
  }
}

/** Install the downloaded update and restart. Windows: the installer closes the app itself. */
export async function installAndRestart(): Promise<void> {
  const p = useUpdater.getState().pending;
  if (!p) return;
  useUpdater.setState({ status: "installing" });
  try {
    await p.install();
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch (e) {
    useUpdater.setState({ status: "ready", error: errorMessage(e) || tr("updates.installFailed") });
  }
}

let timer: ReturnType<typeof setInterval> | null = null;

/** Start (or stop) the automatic checks according to the user's choice. */
export function scheduleChecks(enabled: boolean): void {
  if (timer) clearInterval(timer);
  timer = null;
  if (!enabled || !isTauri) return;
  setTimeout(() => void checkForUpdate(false), FIRST_CHECK_DELAY);
  timer = setInterval(() => void checkForUpdate(false), CHECK_EVERY);
}

import type { DownloadEvent, DownloadOptions } from "@tauri-apps/plugin-updater";
import { createUpdater, type UpdateFailureStep, type UpdateProgress, type UpdateState } from "./update";

/** Bounds the installer download so a stalled socket never leaves Settings stuck indefinitely. */
export const DOWNLOAD_TIMEOUT_MS = 180_000;

type UpdateHandle = {
  version: string;
  close(): Promise<void>;
  downloadAndInstall(onEvent?: (event: DownloadEvent) => void, options?: DownloadOptions): Promise<void>;
};

type Transport = {
  configured(): Promise<boolean>;
  check(): Promise<UpdateHandle | null>;
  onFailure?: (step: UpdateFailureStep) => void;
};

export function createUpdateService(transport: Transport, notify: (state: UpdateState) => void = () => {}) {
  let pending: UpdateHandle | null = null;
  let updater = createUpdater({ configured: false, check: async () => null, install: async () => {} }, notify);
  let started = false;
  return {
    get state() { return updater.state; },
    async start() {
      if (started) return;
      started = true;
      let configured = false;
      try { configured = await transport.configured(); } catch { /* fail closed */ }
      updater = createUpdater({
        configured,
        async check() {
          if (pending) {
            const previous = pending;
            pending = null;
            try { await previous.close(); } catch { /* stale or already closed; never block recheck */ }
          }
          pending = await transport.check();
          return pending;
        },
        async install(onProgress: (progress: UpdateProgress) => void) {
          if (!pending) throw new Error("No update selected");
          let downloaded = 0;
          let total: number | null = null;
          await pending.downloadAndInstall(event => {
            if (event.event === "Started") {
              const len = event.data.contentLength;
              total = typeof len === "number" && len > 0 ? len : null;
              onProgress({ phase: "downloading", downloaded, total });
            } else if (event.event === "Progress") {
              downloaded += event.data.chunkLength;
              onProgress({ phase: "downloading", downloaded, total });
            } else if (event.event === "Finished") {
              onProgress({ phase: "applying", downloaded, total });
            }
          }, { timeout: DOWNLOAD_TIMEOUT_MS });
        },
        onFailure: transport.onFailure,
      }, notify);
      notify(updater.state);
      if (configured) await updater.check();
    },
    async check(options?: { background?: boolean }) { await updater.check(options); },
    async install() { await updater.install(); },
  };
}

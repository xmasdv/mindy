import { invoke, isTauri } from "@tauri-apps/api/core";
import { check } from "@tauri-apps/plugin-updater";
import { createUpdateService } from "./update-service";
import type { UpdateState } from "./update";

let state: UpdateState = { status: "unconfigured" };
const listeners = new Set<(value: UpdateState) => void>();
export const updates = createUpdateService({
  configured: async () => isTauri() && await invoke<boolean>("updater_configured"),
  check: () => check({ timeout: 15000 }),
  onFailure: step => {
    if (isTauri()) void invoke("log_updater_failure", { step }).catch(() => {});
  },
}, value => { state = value; for (const listener of listeners) listener(value); });
export function subscribeUpdates(listener: (value: UpdateState) => void) {
  listeners.add(listener);
  listener(state);
  return () => { listeners.delete(listener); };
}

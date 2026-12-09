import { createUpdater, type UpdateState } from "./update";

type UpdateHandle = { version: string; close(): Promise<void>; downloadAndInstall(): Promise<void> };
type Transport = { configured(): Promise<boolean>; check(): Promise<UpdateHandle | null> };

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
          if (pending) { await pending.close(); pending = null; }
          pending = await transport.check();
          return pending;
        },
        async install() {
          if (!pending) throw new Error("No update selected");
          await pending.downloadAndInstall();
        },
      }, notify);
      notify(updater.state);
      if (configured) await updater.check();
    },
    async check() { await updater.check(); },
    async install() { await updater.install(); },
  };
}

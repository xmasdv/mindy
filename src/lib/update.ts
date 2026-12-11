import type { ErrorReason } from "./errors";

export type UpdateState =
  | { status: "unconfigured" | "idle" | "checking" | "current" | "installing" | "installed" }
  | { status: "available"; version: string }
  /** The step that failed (`detail` "check" or "install"); the interface words it (errors.ts). */
  | { status: "error"; error: ErrorReason };

type UpdateAdapter = {
  configured: boolean;
  check: () => Promise<{ version: string } | null>;
  install: () => Promise<void>;
};

/** Keeps discovery separate from the user's explicit installation action. */
export function createUpdater(adapter: UpdateAdapter, onChange: (state: UpdateState) => void = () => {}) {
  let state: UpdateState = { status: adapter.configured ? "idle" : "unconfigured" };
  function setState(next: UpdateState) {
    state = next;
    onChange(next);
  }
  // The updater plugin throws plain strings, so only the step that failed is known: never its text.
  function failure(step: "check" | "install") {
    setState({ status: "error", error: { kind: "update_failed", detail: step } });
  }
  return {
    get state() { return state; },
    async check() {
      if (!adapter.configured || state.status === "checking" || state.status === "installing") return;
      setState({ status: "checking" });
      try {
        const update = await adapter.check();
        setState(update ? { status: "available", version: update.version } : { status: "current" });
      } catch { failure("check"); }
    },
    async install() {
      if (state.status !== "available") return;
      setState({ status: "installing" });
      try {
        await adapter.install();
        setState({ status: "installed" });
      } catch { failure("install"); }
    },
  };
}

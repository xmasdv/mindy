import type { ErrorReason } from "./errors";

export type UpdateProgress = {
  phase: "downloading" | "applying";
  downloaded: number;
  total: number | null;
};

export type UpdateFailureStep = "check" | "download" | "install";

export type UpdateState =
  | { status: "unconfigured" | "idle" | "checking" | "current" | "installed" }
  | { status: "available"; version: string }
  | { status: "installing"; progress: UpdateProgress }
  /** The step that failed (`detail` "check" or "install"); the interface words it (errors.ts). */
  | { status: "error"; error: ErrorReason };

type UpdateAdapter = {
  configured: boolean;
  check: () => Promise<{ version: string } | null>;
  install: (onProgress: (progress: UpdateProgress) => void) => Promise<void>;
  onFailure?: (step: UpdateFailureStep) => void;
};

/** Keeps discovery separate from the user's explicit installation action. */
export function createUpdater(adapter: UpdateAdapter, onChange: (state: UpdateState) => void = () => {}) {
  let state: UpdateState = { status: adapter.configured ? "idle" : "unconfigured" };
  function setState(next: UpdateState) {
    state = next;
    onChange(next);
  }
  // The updater plugin throws plain strings, so only the step that failed is known: never its text.
  function failure(step: "check" | "install", logStep: UpdateFailureStep) {
    adapter.onFailure?.(logStep);
    setState({ status: "error", error: { kind: "update_failed", detail: step } });
  }
  return {
    get state() { return state; },
    async check(options?: { background?: boolean }) {
      if (!adapter.configured || state.status === "checking" || state.status === "installing") return;
      const previous = state;
      if (!options?.background) setState({ status: "checking" });
      try {
        const update = await adapter.check();
        setState(update ? { status: "available", version: update.version } : { status: "current" });
      } catch {
        if (options?.background) {
          adapter.onFailure?.("check");
          // Background checks stay silent and preserve any already-known state (including available).
          if (state.status !== previous.status) setState(previous);
        } else {
          failure("check", "check");
        }
      }
    },
    async install() {
      if (state.status !== "available") return;
      const current: { phase: UpdateProgress["phase"] } = { phase: "downloading" };
      setState({ status: "installing", progress: { phase: current.phase, downloaded: 0, total: null } });
      try {
        await adapter.install(progress => {
          if (state.status !== "installing") return;
          current.phase = progress.phase;
          setState({ status: "installing", progress });
        });
        setState({ status: "installed" });
      } catch {
        failure("install", current.phase === "applying" ? "install" : "download");
      }
    },
  };
}

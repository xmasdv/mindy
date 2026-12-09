export type UpdateState =
  | { status: "unconfigured" | "idle" | "checking" | "current" | "installing" | "installed" }
  | { status: "available"; version: string }
  | { status: "error"; message: string };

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
  function failure(error: unknown) {
    setState({ status: "error", message: error instanceof Error ? error.message : String(error) });
  }
  return {
    get state() { return state; },
    async check() {
      if (!adapter.configured || state.status === "checking" || state.status === "installing") return;
      setState({ status: "checking" });
      try {
        const update = await adapter.check();
        setState(update ? { status: "available", version: update.version } : { status: "current" });
      } catch (error) { failure(error); }
    },
    async install() {
      if (state.status !== "available") return;
      setState({ status: "installing" });
      try {
        await adapter.install();
        setState({ status: "installed" });
      } catch (error) { failure(error); }
    },
  };
}

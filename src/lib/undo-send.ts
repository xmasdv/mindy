// The transport is invoked only after the grace period, never on cancellation.
export function createUndoSend<T>(transport: (message: T) => Promise<void>, delayMs: number) {
  let phase: "idle" | "pending" | "sending" = "idle";
  let timer: ReturnType<typeof setTimeout>;
  let cancelPending: (() => void) | undefined;

  return {
    start(message: T): Promise<"sent" | "cancelled"> {
      if (phase !== "idle") throw new Error("A send is already in progress.");
      phase = "pending";
      return new Promise((resolve, reject) => {
        cancelPending = () => {
          clearTimeout(timer);
          phase = "idle";
          cancelPending = undefined;
          resolve("cancelled");
        };
        const dispatch = () => {
          clearTimeout(timer);
          phase = "sending";
          cancelPending = undefined;
          void Promise.resolve().then(() => transport(message)).then(
            () => { phase = "idle"; resolve("sent"); },
            (error: unknown) => { phase = "idle"; reject(error); },
          );
        };
        timer = setTimeout(dispatch, delayMs);
      });
    },
    cancel(): boolean {
      if (phase !== "pending" || !cancelPending) return false;
      cancelPending();
      return true;
    },
  };
}

/** Grace period before a message leaves, in seconds; the toast counts it down. */
export const UNDO_SEND_SECONDS = 5;
export const UNDO_SEND_MS = UNDO_SEND_SECONDS * 1000;

import { t } from "./i18n";
import { requestUpdateFocus, setLastCategory } from "./settings-nav";
import { toasts, type ToastAction } from "./toast.svelte";
import { ui } from "./ui.svelte";
import type { UpdateState } from "./update";
import { subscribeUpdates, updates } from "./update-client";

export const UPDATE_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
export const ANNOUNCED_VERSION_KEY = "mindy.update.announced";

const NON_MAIN_PREFIXES = ["/compose", "/message", "/contacts"] as const;

export function isMainWindow(pathname = typeof window !== "undefined" ? window.location.pathname : "/"): boolean {
  return !NON_MAIN_PREFIXES.some((prefix) => pathname.startsWith(prefix));
}

export function openUpdatesSettings(): void {
  requestUpdateFocus();
  setLastCategory("updates");
  ui.settingsOpen = true;
}

function readAnnouncedVersion(): string | null {
  try {
    return localStorage.getItem(ANNOUNCED_VERSION_KEY);
  } catch {
    return null;
  }
}

function writeAnnouncedVersion(version: string): void {
  try {
    localStorage.setItem(ANNOUNCED_VERSION_KEY, version);
  } catch {
    /* ignore storage failures */
  }
}

type UpdateNoticeDeps = {
  start: () => Promise<void>;
  check: (options?: { background?: boolean }) => Promise<void>;
  getState: () => UpdateState;
  subscribe: (listener: (state: UpdateState) => void) => () => void;
  offerToast: (message: string, action: ToastAction) => void;
  openUpdates: () => void;
  now?: () => number;
};

export function createUpdateNoticeController(deps: UpdateNoticeDeps) {
  const now = deps.now ?? (() => Date.now());

  return {
    mount(pathname?: string): () => void {
      if (!isMainWindow(pathname)) return () => {};

      let lastCheckAt = now();
      let checking = false;

      const maybeAnnounce = (state: UpdateState) => {
        if (state.status !== "available") return;
        if (readAnnouncedVersion() === state.version) return;
        writeAnnouncedVersion(state.version);
        deps.offerToast(
          t("updates.toastAvailable", { version: state.version }),
          { label: t("updates.seeUpdate"), run: deps.openUpdates },
        );
      };

      const runBackgroundCheck = () => {
        const { status } = deps.getState();
        if (checking || status === "checking" || status === "installing") return;
        checking = true;
        lastCheckAt = now();
        void deps.check({ background: true }).finally(() => {
          checking = false;
        });
      };

      const unsub = deps.subscribe((state) => {
        if (state.status === "checking") lastCheckAt = now();
        maybeAnnounce(state);
      });

      lastCheckAt = now();
      void deps.start();

      const timer = setInterval(runBackgroundCheck, UPDATE_CHECK_INTERVAL_MS);
      const onFocus = () => {
        if (now() - lastCheckAt >= UPDATE_CHECK_INTERVAL_MS) {
          runBackgroundCheck();
        }
      };
      window.addEventListener("focus", onFocus);

      return () => {
        unsub();
        clearInterval(timer);
        window.removeEventListener("focus", onFocus);
      };
    },
  };
}

export function mountMainUpdateNotice(start: () => Promise<void> = () => updates.start()): () => void {
  const controller = createUpdateNoticeController({
    start,
    check: (options) => updates.check(options),
    getState: () => updates.state,
    subscribe: subscribeUpdates,
    offerToast: (message, action) => { toasts.offer(message, action); },
    openUpdates: openUpdatesSettings,
  });
  return controller.mount();
}

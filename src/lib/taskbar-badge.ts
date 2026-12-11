// Taskbar unread badge: sends the unified unread total to the backend (Windows
// overlay icon), debounced, and only when the value shown would change.

export const BADGE_KEY = "mindy.ui.taskbarBadge";
export const BADGE_DELAY_MS = 300;

/** The number the badge should show: the total, or 0 (nothing) when the setting is off. */
export function badgeCount(total: number, enabled: boolean): number {
  return enabled ? Math.max(0, Math.floor(total) || 0) : 0;
}

export function parseBadgeSetting(raw: string | null): boolean {
  return raw !== "false";
}

export function createBadgeSync(send: (count: number) => Promise<unknown>, delay = BADGE_DELAY_MS) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let sent: number | null = null;
  return {
    update(total: number, enabled: boolean) {
      const count = badgeCount(total, enabled);
      clearTimeout(timer);
      timer = setTimeout(() => {
        if (count === sent) return;
        sent = count;
        send(count).catch(() => {
          sent = null; // try again on the next change
        });
      }, delay);
    },
  };
}

// Per-account provider rate-limit state and retry-time formatting.
import { t } from "#lib/i18n";
import type { RateLimitEvent } from "./types";

/** Updates the per-account rate-limit map (account id -> retry epoch ms) from a backend event. */
export function applyRateLimitEvent(
  current: Record<string, number>,
  event: RateLimitEvent,
): Record<string, number> {
  const next = { ...current };
  if (typeof event.retryAtMs === "number" && Number.isFinite(event.retryAtMs) && event.retryAtMs > 0) {
    next[event.accountId] = event.retryAtMs;
  } else {
    delete next[event.accountId];
  }
  return next;
}

/** Formats the remaining time until `retryAtMs` using the real backoff deadline. */
export function formatRetryIn(retryAtMs: number, nowMs: number = Date.now()): string {
  const remainingMs = retryAtMs - nowMs;
  if (!Number.isFinite(remainingMs) || remainingMs <= 0) {
    return t("rateLimit.retryingSoon");
  }
  const remainingSeconds = Math.ceil(remainingMs / 1000);
  if (remainingSeconds < 60) {
    return t("rateLimit.retryInSeconds", { seconds: remainingSeconds });
  }
  const remainingMinutes = Math.ceil(remainingSeconds / 60);
  return t("rateLimit.retryInMinutes", { minutes: remainingMinutes });
}

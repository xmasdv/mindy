// Preferences and signature settings, held in memory: the notification switches, the "mark as read" and
// taskbar-badge settings (kept in localStorage like the theme), and the saved signatures with their
// per-account defaults. Signatures are settings, not mail. The logic that changes them lives in
// mail/prefs.ts and mail/signatures.ts.
import { parseReading, type ReadingSettings } from "../list-actions";
import { loadForgottenAttachmentCheck } from "../forgotten-attachment";
import { BADGE_KEY, parseBadgeSetting } from "../taskbar-badge";
import type { Signature } from "../types";

export const READING_KEY = "mindy.ui.reading";
export const SIDEBAR_COLLAPSED_KEY = "mindy.ui.sidebarCollapsed";

export function loadSidebarCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === "true";
  } catch {
    return false;
  }
}

export function loadTaskbarBadge(): boolean {
  try {
    return parseBadgeSetting(localStorage.getItem(BADGE_KEY));
  } catch {
    return true;
  }
}

export function loadReading(): ReadingSettings {
  try {
    return parseReading(localStorage.getItem(READING_KEY));
  } catch {
    return parseReading(null);
  }
}

export class PrefsStore {
  notificationsEnabled = $state(true);
  notificationSound = $state(true);
  /** "Mark as read" preference. */
  reading = $state<ReadingSettings>(loadReading());
  /** Show the unread total on the taskbar icon. */
  taskbarBadge = $state(loadTaskbarBadge());
  /** Keep the sidebar collapsed to the icon rail even on wide windows. */
  sidebarCollapsed = $state(loadSidebarCollapsed());
  /** Group related replies into a single conversation row in folder lists. */
  conversations = $state(false);
  /** Show a discreet warning dot for unverified senders in the Inbox list. */
  listAuthenticityMarker = $state(true);
  /** Warn before sending when the non-quoted body mentions an attachment but none are attached. */
  forgottenAttachmentCheck = $state(loadForgottenAttachmentCheck());

  setSidebarCollapsed(collapsed: boolean) {
    this.sidebarCollapsed = collapsed;
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(collapsed));
    } catch {
      /* storage unavailable */
    }
  }

  /** Saved signatures and the default signature id per account id. */
  signatures = $state<Signature[]>([]);
  signatureDefaults = $state<Record<string, string>>({});
  /** Default signature id per account id for replies and forwards. */
  signatureReplyDefaults = $state<Record<string, string>>({});
  /** Signature ids hidden while their delete waits for its undo window. */
  pendingSignatureDeletes = $state<string[]>([]);
  signaturesLoading: Promise<void> | null = null;

  /** Saved signatures without those waiting to be deleted. */
  get visibleSignatures(): Signature[] {
    return this.signatures.filter((s) => !this.pendingSignatureDeletes.includes(s.id));
  }

  /** Forgets the signature defaults of a removed account. */
  discardAccount(accountId: string) {
    delete this.signatureDefaults[accountId];
    delete this.signatureReplyDefaults[accountId];
  }
}

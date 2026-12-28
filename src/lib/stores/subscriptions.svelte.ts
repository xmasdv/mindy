// Reactive store for Subscriptions view, Unsubscribe confirmation, Block sender, and Sender Sweep.
import { api, openExternal } from "#lib/api";
import { userMessage } from "#lib/errors";
import { t, tp } from "#lib/i18n";
import { assessLink, type LinkWarnReason } from "#lib/link-safety";
import { mail } from "#lib/store.svelte";
import { toasts } from "#lib/toast.svelte";
import type {
  MessageRef,
  SubscriptionGroup,
  SweepPreview,
  UnsubscribeInfo,
} from "#lib/types";

export type UnsubscribePrompt =
  | {
      mode: "oneClick";
      message: MessageRef;
      senderLabel: string;
      host: string;
      busy: boolean;
    }
  | {
      mode: "https";
      url: string;
      host: string;
      senderLabel: string;
      reason?: LinkWarnReason;
      note?: "unverified" | "junk";
    };

export interface SweepPrompt {
  mode: "delete" | "move";
  preview: SweepPreview;
  keepLatest: boolean;
  targetFolder: string;
  busy: boolean;
}

class SubscriptionsStore {
  viewOpen = $state(false);
  accountFilter = $state<string | null>(null);
  groups = $state<SubscriptionGroup[]>([]);
  indexEnabled = $state(true);
  loading = $state(false);
  unsubscribePrompt = $state<UnsubscribePrompt | null>(null);
  sweepPrompt = $state<SweepPrompt | null>(null);
  sweepSearching = $state(false);

  openView() {
    this.viewOpen = true;
    void this.load();
  }

  closeView() {
    this.viewOpen = false;
  }

  setAccountFilter(accountId: string | null) {
    this.accountFilter = accountId;
    void this.load();
  }

  async load() {
    this.loading = true;
    try {
      const result = await api.listSubscriptions(this.accountFilter);
      this.groups = result.groups;
      this.indexEnabled = result.indexEnabled;
    } catch (error) {
      toasts.error(t("subscriptions.loadFailed", { reason: userMessage(error) }));
    } finally {
      this.loading = false;
    }
  }

  /**
   * Starts the unsubscribe flow for a message or subscription group.
   * Never sends automatically:
   * - RFC 8058 One-Click (verified & non-Junk): opens confirmation showing real destination host.
   * - mailto:-only (or mailto fallback when one-click is disallowed and no https): opens compose draft.
   * - https:-only (or when one-click is disallowed): checks deceptive-link guard and asks confirmation.
   */
  requestUnsubscribe(
    info: UnsubscribeInfo,
    message: MessageRef,
    senderLabel: string,
    senderEmail: string,
    inJunk: boolean,
  ) {
    if (info.oneClick && info.oneClickAllowed && !inJunk && info.httpsHost) {
      this.unsubscribePrompt = {
        mode: "oneClick",
        message,
        senderLabel,
        host: info.httpsHost,
        busy: false,
      };
      return;
    }

    if (info.httpsUrl && info.httpsHost) {
      const senderDomain = senderEmail.includes("@") ? senderEmail.split("@")[1] : "";
      const verdict = assessLink(info.httpsUrl, senderDomain || info.httpsHost);
      const note = info.oneClick ? (inJunk ? "junk" : "unverified") : undefined;
      this.unsubscribePrompt = {
        mode: "https",
        url: info.httpsUrl,
        host: info.httpsHost,
        senderLabel,
        ...(verdict.safe ? {} : { reason: verdict.reason }),
        ...(note ? { note } : {}),
      };
      return;
    }

    if (info.mailto) {
      mail.composeMailto(info.mailto);
      toasts.info(t("subscriptions.mailtoPrepared"));
    }
  }

  cancelUnsubscribe() {
    if (this.unsubscribePrompt?.mode === "oneClick" && this.unsubscribePrompt.busy) return;
    this.unsubscribePrompt = null;
  }

  async confirmUnsubscribe() {
    const prompt = this.unsubscribePrompt;
    if (!prompt) return;

    if (prompt.mode === "https") {
      this.unsubscribePrompt = null;
      await openExternal(prompt.url);
      return;
    }

    if (prompt.busy) return;
    this.unsubscribePrompt = { ...prompt, busy: true };
    try {
      const host = await api.unsubscribeOneClick(prompt.message);
      this.unsubscribePrompt = null;
      toasts.success(t("subscriptions.oneClickDone", { host }));
    } catch (error) {
      this.unsubscribePrompt = { ...prompt, busy: false };
      toasts.error(t("subscriptions.oneClickFailed", { reason: userMessage(error) }));
    }
  }

  async blockSender(accountId: string, senderEmail: string) {
    const email = senderEmail.trim().toLowerCase();
    if (!email) return;
    try {
      const result = await api.blockSender(accountId, email);
      if (result.created) {
        toasts.success(t("subscriptions.blocked", { email }));
      } else {
        toasts.info(t("subscriptions.alreadyBlocked", { email }));
      }
      if (this.viewOpen) {
        this.groups = this.groups.map((g) =>
          g.accountId === accountId && g.senderEmail === email ? { ...g, blocked: true } : g,
        );
      }
    } catch (error) {
      toasts.error(t("subscriptions.blockFailed", { reason: userMessage(error) }));
    }
  }

  async requestSweep(
    accountId: string,
    senderEmail: string,
    folderPath: string | null,
    mode: "delete" | "move",
  ) {
    const email = senderEmail.trim().toLowerCase();
    if (!email || this.sweepSearching) return;
    this.sweepSearching = true;
    toasts.info(t("subscriptions.sweepSearching", { email }));
    try {
      const preview = await api.sweepSenderPreview(accountId, email, folderPath);
      if (preview.totalCount === 0) {
        toasts.info(t("subscriptions.sweepNone", { email }));
        return;
      }
      if (mode === "move") {
        mail.loadMissingFolders();
      }
      const folders = mail.accounts.folders[accountId] ?? [];
      const defaultTarget =
        folders.find((f) => f.selectable && f.role === "archive")?.path ??
        folders.find((f) => f.selectable && f.path !== folderPath && f.role !== "trash" && f.role !== "junk")?.path ??
        folders.find((f) => f.selectable)?.path ??
        "";
      this.sweepPrompt = {
        mode,
        preview,
        keepLatest: false,
        targetFolder: defaultTarget,
        busy: false,
      };
    } catch (error) {
      toasts.error(t("subscriptions.sweepPreviewFailed", { email, reason: userMessage(error) }));
    } finally {
      this.sweepSearching = false;
    }
  }

  cancelSweep() {
    if (this.sweepPrompt?.busy) return;
    this.sweepPrompt = null;
  }

  async confirmSweep() {
    const prompt = this.sweepPrompt;
    if (!prompt || prompt.busy) return;
    if (prompt.mode === "move" && !prompt.targetFolder) return;

    this.sweepPrompt = { ...prompt, busy: true };
    try {
      const action =
        prompt.mode === "delete"
          ? ({ kind: "delete" } as const)
          : ({ kind: "move", targetFolder: prompt.targetFolder } as const);
      const result = await api.sweepSenderExecute(
        prompt.preview.accountId,
        prompt.preview.messages,
        action,
        prompt.keepLatest,
      );
      this.sweepPrompt = null;
      const email = prompt.preview.senderEmail;
      if (prompt.mode === "delete") {
        toasts.success(tp("subscriptions.sweepDeleted", result.affected, { email }));
      } else {
        toasts.success(tp("subscriptions.sweepMoved", result.affected, { email }));
      }
      if (this.viewOpen) {
        void this.load();
      } else {
        void mail.refresh();
      }
    } catch (error) {
      this.sweepPrompt = { ...prompt, busy: false };
      toasts.error(t("subscriptions.sweepFailed", { reason: userMessage(error) }));
    }
  }
}

export const subscriptionsUi = new SubscriptionsStore();

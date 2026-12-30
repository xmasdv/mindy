// Typed wrappers for the Tauri command contract (see docs/ARCHITECTURE.md).
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { DiscoveredSettings } from "./autodiscover";
import type { ApiCommand } from "./commands";
import type { DeleteOutcome } from "./delete-confirm";
import type {
  AddressBook,
  BlockSenderResult,
  Contact,
  ContactSettings,
  ConversationAction,
  ConversationActionResult,
  ConversationCursor,
  ConversationPage,
  DeleteResult,
  DuplicateAction,
  Group,
  ImportPreview,
  ImportSummary,
  PhotoInput,
  RowDecision,
  SubscriptionsList,
  SweepAction,
  SweepPreview,
  SweepResult,
  UndoOutcome,
  VcardExported,
  VcardVersion,
} from "./ipc-types.generated";
import type {
  Account,
  Identity,
  ImipReplyInput,
  FlagName,
  Folder,
  FolderSnapshot,
  FolderRef,
  FolderStatus,
  FolderStatusEvent,
  GeneralSettings,
  LocalEmlDetail,
  MailChangedEvent,
  MessageRef,
  MoveResult,
  SendResult,
  MessageDetail,
  MessagePage,
  CachedPage,
  NewMailEvent,
  RateLimitEvent,
  WatcherStatusEvent,
  NewPasswordAccount,
  AccountUpdateInput,
  OpenMessageTarget,
  OsOpenEvent,
  OutgoingMessage,
  AttachmentFile,
  DraftDetail,
  DraftRef,
  DraftSaved,
  Rule,
  ApplyRuleResult,
  RuleList,
  Signature,
  SavedSignature,
  SignatureImage,
  OptimizeSummary,
  SignaturesData,
  SignatureDefaultKind,
  UnifiedCursor,
  UnifiedPage,
  SearchFilters,
  SearchScope,
  SpecialFolders,
  SpecialFoldersInfo,
} from "./types";

export const PAGE_SIZE = 50;

/** True inside the Tauri webview. */
export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Backend errors serialize to a readable string; normalize anything else. */
function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  if (error && typeof error === "object" && "message" in error) {
    return String((error as { message: unknown }).message);
  }
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

/**
 * Typed IPC errors (`{ kind, detail?, retryAfter?, message }`) keep their fields on the thrown
 * Error so `errorKind`/`userMessage` can read them; anything else becomes a plain Error.
 */
function toError(error: unknown): Error {
  if (error && typeof error === "object" && typeof (error as { kind?: unknown }).kind === "string") {
    const { message, ...fields } = error as { message?: unknown };
    return Object.assign(new Error(typeof message === "string" ? message : ""), fields);
  }
  return new Error(errorMessage(error));
}

async function call<T>(command: ApiCommand, args?: Record<string, unknown>): Promise<T> {
  // Strip Svelte state proxies so the IPC layer receives plain data.
  const plain = args ? (JSON.parse(JSON.stringify(args)) as Record<string, unknown>) : undefined;
  try {
    if (isTauri) return await invoke<T>(command, plain);
    if (import.meta.env.DEV) {
      // Browser-only preview with sample data (`npm run dev` outside Tauri).
      const { mockInvoke } = await import("./mock");
      return (await mockInvoke(command, plain ?? {})) as T;
    }
  } catch (error) {
    throw toError(error);
  }
  throw new Error("Mindy must run inside its desktop app.");
}

export type MicrosoftAccountKind = "personal" | "work";

export const api = {
  listAccounts: () => call<Account[]>("list_accounts"),
  googleSignInAvailable: () => call<boolean>("google_sign_in_available"),
  microsoftSignInAvailable: () => call<boolean>("microsoft_sign_in_available"),
  discoverMailSettings: (email: string) => call<DiscoveredSettings | null>("discover_mail_settings", { email }),
  addPasswordAccount: (input: NewPasswordAccount) => call<Account>("add_password_account", { input }),
  addGoogleAccount: (loginHint?: string) =>
    call<Account>("add_google_account", { loginHint: loginHint || null }),
  addMicrosoftAccount: (loginHint?: string, kind?: MicrosoftAccountKind) =>
    call<Account>("add_microsoft_account", { loginHint: loginHint || null, kind: kind ?? null }),
  /** Saves an account edit; a changed server, username or password is tested by signing in first. */
  updateAccount: (input: AccountUpdateInput) => call<Account>("update_account", { input }),
  /** Explicitly retries an auth-paused account with a single interactive sign-in probe. */
  retryAccount: (accountId: string) => call<null>("retry_account", { accountId }),
  /** Signs an OAuth account in again as the same address; its settings, rules and local index are kept. */
  reauthAccount: (accountId: string) => call<null>("reauth_account", { accountId }),
  /** Cancels the Google or Microsoft sign-in in progress (adding an account or signing in again), if any. */
  cancelSignIn: () => call<null>("cancel_sign_in"),
  /** The ids of the accounts whose credentials were rejected and wait for a sign-in or a retry. */
  authPausedAccounts: () => call<string[]>("auth_paused_accounts"),
  /** Accounts currently rate-limited by their provider, mapped to retry epoch ms. */
  rateLimitedAccounts: () => call<Record<string, number>>("rate_limited_accounts"),
  /** `ids` must list every account once, in the new order. */
  reorderAccounts: (ids: string[]) => call<Account[]>("reorder_accounts", { ids }),
  removeAccount: (accountId: string) => call<null>("remove_account", { accountId }),
  listFolders: (accountId: string) => call<Folder[]>("list_folders", { accountId }),
  getSpecialFolders: (accountId: string) => call<SpecialFoldersInfo>("get_special_folders", { accountId }),
  /** Saves the manual special-folder mapping; a role left out is automatic. */
  setSpecialFolders: (accountId: string, mapping: SpecialFolders) => call<null>("set_special_folders", { accountId, mapping }),
  createFolder: (accountId: string, name: string) => call<null>("create_folder", { accountId, name }),
  renameFolder: (accountId: string, folder: string, name: string) => call<null>("rename_folder", { accountId, folder, name }),
  deleteFolder: (accountId: string, folder: string) => call<null>("delete_folder", { accountId, folder }),
  moveFolder: (accountId: string, folder: string, parent: string | null) => call<null>("move_folder", { accountId, folder, parent }),
  /** The count, UIDVALIDITY and highest UID (`maxUid`) the "empty folder" confirmation is bound to. */
  folderSnapshot: (accountId: string, folder: string) => call<FolderSnapshot>("folder_snapshot", { accountId, folder }),
  /**
   * Permanently deletes the messages of a Trash or Junk folder; returns how many. Only the generation in
   * `folder.uidValidity` and the UIDs up to `maxUid` (both from the snapshot the user confirmed) are touched.
   */
  emptyFolder: (folder: FolderRef, maxUid: number) => call<number>("empty_folder", { folder, maxUid }),
  /** Marks every unread message of the folder as read; returns how many. Not destructive, so it takes no generation. */
  markFolderRead: (accountId: string, folder: string) => call<number>("mark_folder_read", { accountId, folder }),
  listMessages: (accountId: string, folder: string, page: number, pageSize = PAGE_SIZE) =>
    call<MessagePage>("list_messages", { accountId, folder, page, pageSize }),
  /** Headers kept in the encrypted local index; empty when it is off or the folder was never opened. */
  cachedMessages: (accountId: string, folder: string) =>
    call<CachedPage | null>("cached_messages", { accountId, folder }),
  listConversations: (accountId: string, folder: string, cursor: ConversationCursor | null = null, limit = PAGE_SIZE) =>
    call<ConversationPage>("list_conversations", { accountId, folder, cursor, limit }),
  conversationMembers: (message: MessageRef, includeSent = true) =>
    call<MessageRef[]>("conversation_members", { message, includeSent }),
  conversationAction: (
    messages: MessageRef[],
    action: ConversationAction,
    target: string | null = null,
    allowPermanent = false,
  ) => call<ConversationActionResult>("conversation_action", { messages, action, target, allowPermanent }),
  getHeaderCacheEnabled: () => call<boolean>("get_header_cache_enabled"),
  setHeaderCacheEnabled: (enabled: boolean) => call<null>("set_header_cache_enabled", { enabled }),
  clearHeaderCache: () => call<null>("clear_header_cache"),
  folderStatus: (accountId: string, folders: string[]) =>
    call<FolderStatus[]>("folder_status", { accountId, folders }),
  listUnifiedInbox: (cursor: UnifiedCursor | null, pageSize = PAGE_SIZE) =>
    call<UnifiedPage>("list_unified_inbox", { pageSize, cursor }),
  /** Unread or flagged messages across every account's INBOX (server search, never stored). */
  searchUnified: (criterion: "unseen" | "flagged", limit?: number) =>
    call<UnifiedPage>("search_unified", { criterion, limit: limit ?? null }),
  /** Searches every account at once (newest first, at most 200). Server-side each time; failures are per account. */
  searchAll: (query: string, filters: SearchFilters, scope: SearchScope) =>
    call<UnifiedPage>("search_all", { query, filters, scope }),
  /** Windows taskbar overlay badge with the unread total (0 clears it; no-op elsewhere). */
  setTaskbarBadge: (count: number) => call<null>("set_taskbar_badge", { count }),
  getNotificationsEnabled: () => call<boolean>("get_notifications_enabled"),
  setNotificationsEnabled: (enabled: boolean) => call<null>("set_notifications_enabled", { enabled }),
  /**
   * The brand logo of an address's organisational domain as a data URI (null: none, or lookups off). No mail
   * server is contacted: ask only for rows whose `senderVerified` is true and that are on screen.
   */
  getSenderLogo: (email: string) => call<string | null>("get_sender_logo", { email }),
  getBrandLogosEnabled: () => call<boolean>("get_brand_logos_enabled"),
  setBrandLogosEnabled: (enabled: boolean) => call<null>("set_brand_logos_enabled", { enabled }),
  clearBrandLogos: () => call<null>("clear_brand_logos"),
  getNotificationSound: () => call<boolean>("get_notification_sound"),
  setNotificationSound: (enabled: boolean) => call<null>("set_notification_sound", { enabled }),
  /** Sets how often an account looks for new mail (minutes; null = automatic/instant) and restarts its watcher. */
  setCheckInterval: (accountId: string, minutes: number | null) => call<null>("set_check_interval", { accountId, minutes }),
  sendTestNotification: () => call<null>("send_test_notification"),
  getGeneralSettings: () => call<GeneralSettings>("get_general_settings"),
  setKeepInTray: (enabled: boolean) => call<null>("set_keep_in_tray", { enabled }),
  setConversations: (enabled: boolean) => call<null>("set_conversations", { enabled }),
  setAutostart: (enabled: boolean) => call<null>("set_autostart", { enabled }),
  setTrayUnread: (count: number) => call<null>("set_tray_unread", { count }),
  setWindowBackdrop: (translucent: boolean, dark: boolean) => call<boolean>("set_window_backdrop", { translucent, dark }),
  openComposeWindow: (
    accountId: string,
    options?: {
      handoffId?: string;
      draftFolder?: string;
      draftUid?: number;
      draftUidValidity?: number;
      mode?: "reply" | "replyAll" | "forward";
      sourceFolder?: string;
      sourceUid?: number;
      sourceUidValidity?: number;
    },
  ) => call<string>("open_compose_window", { accountId, options: options ?? null }),
  focusComposeWindow: (label: string) => call<boolean>("focus_compose_window", { label }),
  listComposeWindows: () => call<string[]>("list_compose_windows"),
  openMessageWindow: (message: MessageRef) => call<string>("open_message_window", { message }),
  openLocalEmlWindow: (localId: string) => call<string>("open_local_eml_window", { localId }),
  focusMessageWindow: (label: string) => call<boolean>("focus_message_window", { label }),
  listMessageWindows: () => call<string[]>("list_message_windows"),
  takePendingOsOpens: () => call<OsOpenEvent[]>("take_pending_os_opens"),
  getLocalEml: (localId: string) => call<LocalEmlDetail>("get_local_eml", { localId }),
  closeLocalEml: (localId: string) => call<null>("close_local_eml", { localId }),
  searchMessages: (accountId: string, folder: string, query: string) =>
    call<MessagePage>("search_messages", { accountId, folder, query }),
  /** Every message command takes a `MessageRef`: the server refuses a stale `uidValidity` with `stale_folder`. */
  getMessage: (message: MessageRef, allowRemoteImages = false) => call<MessageDetail>("get_message", { message, allowRemoteImages }),
  getPrintMessage: (message: MessageRef) => call<MessageDetail>("get_print_message", { message }),
  exportMessage: (message: MessageRef) => call<string | null>("export_message", { message }),
  listTrustedSenders: () => call<string[]>("list_trusted_senders"),
  trustSender: (email: string) => call<null>("trust_sender", { email }),
  /** Removes every listed sender in one step (all or none). */
  untrustSenders: (emails: string[]) => call<null>("untrust_senders", { emails }),
  getListAuthenticityMarker: () => call<boolean>("get_list_authenticity_marker"),
  setListAuthenticityMarker: (enabled: boolean) => call<null>("set_list_authenticity_marker", { enabled }),
  /** All messages must be of one folder generation (one `select_bound`); `flag` is one of `seen`, `flagged`, `answered`. */
  setFlag: (messages: MessageRef[], flag: FlagName, enabled: boolean) => call<null>("set_flag", { messages, flag, enabled }),
  moveMessages: (messages: MessageRef[], target: string) => call<number | null>("move_messages", { messages, target }),
  /** Copies each message to a folder of another account, then removes the original. One result per message. */
  moveAcrossAccounts: (messages: MessageRef[], targetAccountId: string, targetFolder: string) =>
    call<MoveResult[]>("move_across_accounts", { messages, targetAccountId, targetFolder }),
  /**
   * Resolves to what the server really did: moved to Trash, or removed for good.
   * `allowPermanent` is only true after the user confirmed: without it the server refuses to delete for good.
   */
  deleteMessages: (messages: MessageRef[], allowPermanent = false) =>
    call<DeleteResult | DeleteOutcome | null>("delete_messages", { messages, allowPermanent }),
  /** Es spam (move to Junk, mark read, $Junk when allowed) or No es spam (back to INBOX, $NotJunk). */
  reportSpam: (messages: MessageRef[], spam: boolean) => call<number | null>("report_spam", { messages, spam }),
  /** Undoes a recent move, archive, junk or Trash action by its session group id. */
  undoMove: (groupId: number) => call<UndoOutcome>("undo_move", { groupId }),
  /** Sends; with `message.source` set (a reply) the backend also stores \Answered on it and says whether it did. */
  sendMessage: (message: OutgoingMessage) => call<SendResult>("send_message", { message }),
  /** Sends an RFC 6047 iMIP METHOD:REPLY RSVP over the account's SMTP transport. */
  sendImipReply: (input: ImipReplyInput) => call<SendResult>("send_imip_reply", { input }),
  saveAttachment: (message: MessageRef, index: number) => call<string | null>("save_attachment", { message, index }),
  /** Saves an inline message image via the native save dialog and attachment safety checks; null when cancelled. */
  saveInlineImage: (bytes: number[], suggestedName: string) =>
    call<string | null>("save_inline_image", { bytes, suggestedName }),
  openAttachment: (message: MessageRef, index: number) => call<null>("open_attachment", { message, index }),
  saveDraft: (message: OutgoingMessage, previous: DraftRef | null) =>
    call<DraftSaved>("save_draft", { message, previous }),
  getDraft: (draft: DraftRef, allowRemoteImages = false) => call<DraftDetail>("get_draft", { draft, allowRemoteImages }),
  /** `draft` is the ref of the message in the account's Drafts folder; one of another generation is refused (`stale_folder`). */
  deleteDraft: (draft: DraftRef) => call<boolean>("delete_draft", { draft }),
  pickAttachments: () => call<AttachmentFile[]>("pick_attachments"),
  describeAttachments: (paths: string[]) => call<AttachmentFile[]>("describe_attachments", { paths }),
  /** Opens the file dialog for a message body image; null when cancelled. */
  pickInlineImage: () => call<SignatureImage | null>("pick_inline_image"),
  /** Validates and optimizes pasted image bytes into a data: URI. */
  prepareInlineImage: (bytes: number[], name: string, maxWidth: number | null) =>
    call<SignatureImage>("prepare_inline_image", { bytes, name, maxWidth }),
  listIdentities: (accountId: string) => call<Identity[]>("list_identities", { accountId }),
  saveIdentity: (accountId: string, identity: Identity) => call<Identity>("save_identity", { accountId, identity }),
  deleteIdentity: (accountId: string, id: string) => call<null>("delete_identity", { accountId, id }),
  listRules: (accountId: string) => call<RuleList>("list_rules", { accountId }),
  saveRule: (rule: Rule) => call<Rule>("save_rule", { rule }),
  deleteRule: (accountId: string, id: string) => call<null>("delete_rule", { accountId, id }),
  /** `ids` must list every rule of the account once, in the new running order. */
  reorderRules: (accountId: string, ids: string[]) => call<Rule[]>("reorder_rules", { accountId, ids }),
  /** Runs one rule on the messages currently in the INBOX (rules otherwise run on new mail only). */
  applyRuleNow: (ruleId: string) => call<ApplyRuleResult>("apply_rule_now", { ruleId }),
  listSignatures: () => call<SignaturesData>("list_signatures"),
  /** `skipImages`: remote image URLs known to fail; they are not fetched again. */
  saveSignature: (signature: Signature, skipImages?: string[]) => call<SavedSignature>("save_signature", { signature, skipImages }),
  deleteSignature: (id: string) => call<null>("delete_signature", { id }),
  /** Opens the file dialog; null when cancelled. The image comes back optimized. */
  pickSignatureImage: () => call<SignatureImage | null>("pick_signature_image"),
  optimizeSignatures: () => call<OptimizeSummary>("optimize_signatures"),
  setDefaultSignature: (accountId: string, signatureId: string | null, kind: SignatureDefaultKind) =>
    call<null>("set_default_signature", { accountId, signatureId, kind }),
  /** The address book without photo bytes; `hasPhoto` says which contacts have one. */
  loadAddressBook: () => call<AddressBook>("load_address_book"),
  /** `photo` null or `{ kind: "keep" }` keeps the stored photo. Returns the saved contact (id and uid set when new). */
  saveContact: (contact: Contact, photo: PhotoInput | null) => call<Contact>("save_contact", { contact, photo }),
  deleteContacts: (ids: string[]) => call<null>("delete_contacts", { ids }),
  saveGroup: (group: Group) => call<Group>("save_group", { group }),
  deleteGroup: (id: string) => call<null>("delete_group", { id }),
  /** The photo as a data: URI, for display only; null when the contact has none. */
  getContactPhoto: (id: string) => call<string | null>("get_contact_photo", { id }),
  /** Opens the image dialog in the backend; base64 of the picked file (for `PhotoInput` upload), null when cancelled. */
  pickContactPhoto: () => call<string | null>("pick_contact_photo"),
  /** Counts one sent message's addresses, while counting is on. Call only after a successful send. */
  recordSent: (addresses: string[]) => call<null>("record_sent", { addresses }),
  getContactSettings: () => call<ContactSettings>("get_contact_settings"),
  setContactSettings: (settings: ContactSettings) => call<null>("set_contact_settings", { settings }),
  /** `ids` null exports the whole book. The save dialog opens in the backend; null when cancelled. */
  exportContacts: (ids: string[] | null, version: VcardVersion) => call<VcardExported | null>("export_contacts", { ids, version }),
  /** Deletes the whole address book and its key. Settings are kept. */
  eraseContacts: () => call<null>("erase_contacts"),
  /** Opens the contacts window, or focuses it when open. In the browser preview it opens the /contacts route in a tab. */
  openContactsWindow: () => call<string>("open_contacts_window"),
  /** Opens the file dialog in the backend (vCard or CSV) and reads the file; null when cancelled. Nothing is written yet. */
  startImport: () => call<ImportPreview | null>("start_import"),
  /** Writes an open import in one step. `defaultAction` applies to duplicates; `overrides` changes single rows. */
  commitImport: (importId: string, defaultAction: DuplicateAction, overrides: RowDecision[]) => call<ImportSummary>("commit_import", { importId, defaultAction, overrides }),
  /** Drops an open import without writing anything. */
  cancelImport: (importId: string) => call<null>("cancel_import", { importId }),
  /** Sends an RFC 8058 one-click unsubscribe POST for a verified non-Junk message. Returns destination host. */
  unsubscribeOneClick: (message: MessageRef) => call<string>("unsubscribe_one_click", { message }),
  /** Lists grouped subscriptions built from the local header index (one account or all). */
  listSubscriptions: (accountId: string | null = null) => call<SubscriptionsList>("list_subscriptions", { accountId }),
  /** Creates a single deduplicated Junk rule for `senderEmail` in `accountId`. */
  blockSender: (accountId: string, senderEmail: string) => call<BlockSenderResult>("block_sender", { accountId, senderEmail }),
  /** Server-side IMAP SEARCH preview for sweeping messages from `senderEmail`. */
  sweepSenderPreview: (accountId: string, senderEmail: string, folderPath: string | null = null) =>
    call<SweepPreview>("sweep_sender_preview", { accountId, senderEmail, folderPath }),
  /** Executes a confirmed sender sweep (delete or move), optionally keeping the latest message. */
  sweepSenderExecute: (accountId: string, messages: MessageRef[], action: SweepAction, keepLatest: boolean) =>
    call<SweepResult>("sweep_sender_execute", { accountId, messages, action, keepLatest }),
};

/** Subscribes to backend mail events (IDLE watchers). A no-op outside Tauri. */
export async function onMailEvents(handlers: {
  changed: (event: MailChangedEvent) => void;
  fresh: (event: NewMailEvent) => void;
  status?: (event: WatcherStatusEvent) => void;
  folderStatus?: (event: FolderStatusEvent) => void;
  rateLimit?: (event: RateLimitEvent) => void;
}): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<MailChangedEvent>("mail:changed", (e) => handlers.changed(e.payload)),
    listen<NewMailEvent>("mail:new", (e) => handlers.fresh(e.payload)),
    listen<WatcherStatusEvent>("watcher:status", (e) => handlers.status?.(e.payload)),
    listen<FolderStatusEvent>("mail:folder-status", (e) => handlers.folderStatus?.(e.payload)),
    listen<RateLimitEvent>("mail:rate-limit", (e) => handlers.rateLimit?.(e.payload)),
  ]);
  return () => offs.forEach((off) => off());
}

/** Subscribes to tray and notification-click events. A no-op outside Tauri. */
export async function onShellEvents(handlers: {
  openMessage: (target: OpenMessageTarget) => void;
  compose: () => void;
  quitRequested?: () => void;
}): Promise<() => void> {
  if (!isTauri) return () => {};
  const offs = await Promise.all([
    listen<null>("shell:quit-requested", () => handlers.quitRequested?.()),
    listen<OpenMessageTarget>("shell:open-message", (e) => handlers.openMessage(e.payload)),
    listen<null>("shell:compose", () => handlers.compose()),
  ]);
  return () => offs.forEach((off) => off());
}

const EXTERNAL_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** Open a tel: link for a normalised number (`+` and digits only). Anything else is ignored. */
export async function openCallLink(href: string): Promise<boolean> {
  if (!/^tel:\+\d{6,15}$/.test(href)) return false;
  if (isTauri) {
    await openUrl(href);
  } else {
    window.location.href = href;
  }
  return true;
}

/** Open an http(s)/mailto link in the system handler. Other schemes are ignored. */
export async function openExternal(href: string): Promise<boolean> {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return false;
  }
  if (!EXTERNAL_PROTOCOLS.has(url.protocol)) return false;
  if (isTauri) {
    await openUrl(url.href);
  } else {
    window.open(url.href, "_blank", "noopener,noreferrer");
  }
  return true;
}

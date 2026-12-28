// Wire types are generated from Rust into `./ipc-types.generated.ts` (verified by `cargo test`).
// This module re-exports them alongside frontend-only row shapes and identity helpers.
import type { ErrorReason } from "./errors";
import type {
  BackendMoveResult,
  FolderRef,
  MessagePage as GeneratedMessagePage,
  MessageRef,
  MessageSummary,
  SpecialFolders,
  ThreadKey,
  ThreadSource,
  UnifiedMessage,
  UnifiedPage as GeneratedUnifiedPage,
  WatcherStatusEvent,
} from "./ipc-types.generated";

export type {
  Account,
  AccountUpdateInput,
  Address,
  AnsweredOutcome,
  ApplyRuleResult,
  AttachmentFile,
  AttachmentInfo,
  AttachmentRef,
  AuthMethod,
  BlockSenderResult,
  CachedPage,
  CachedRow,
  CalendarInvitation,
  CalendarMethod,
  CalendarPerson,
  CalendarRsvpStatus,
  ConversationAction,
  ConversationActionResult,
  ConversationCursor,
  ConversationPage,
  ConversationRow,
  DeleteOutcome,
  DeleteResult,
  DiscoverSource,
  DiscoveredSettings,
  DraftDetail,
  DraftSaved,
  FlagName,
  Folder,
  FolderRef,
  FolderRole,
  FolderSnapshot,
  FolderStatus,
  FolderStatusEvent,
  ForwardAttachments,
  GeneralSettings,
  Identity,
  ImageReplacement,
  ImipReplyInput,
  ImipResponse,
  InvalidRule,
  LocalEmlDetail,
  MailChangedEvent,
  MailtoDraft,
  MessageDetail,
  MessageRef,
  MessageSummary,
  MoveStatus,
  NewMailEvent,
  NewPasswordAccount,
  OpenMessageTarget,
  OptimizeSummary,
  OsOpenEvent,
  OutgoingMessage,
  RateLimitEvent,
  RemoteImages,
  Rule,
  RuleAction,
  RuleCondition,
  RuleField,
  RuleList,
  RuleMatch,
  RuleOp,
  SavedSignature,
  SearchFilters,
  SearchScope,
  Security,
  SendResult,
  SenderState,
  ServerConfig,
  Signature,
  SignatureImage,
  SignatureImageFailure,
  SignaturesData,
  SpecialFolders,
  SpecialFoldersInfo,
  SubscriptionGroup,
  SubscriptionsList,
  SweepAction,
  SweepPreview,
  SweepResult,
  ThreadKey,
  ThreadSource,
  UndoOutcome,
  UndoRefusal,
  UnifiedFailure,
  UnifiedMessage,
  UnifiedSearchCriterion,
  UnsubscribeInfo,
  WatcherState,
  WatcherStatusEvent,
} from "./ipc-types.generated";

/** The special-folder roles the user may map by hand (keys of Rust `SpecialFolders`). */
export type SpecialRole = keyof SpecialFolders;

/** A row of a folder page, as the backend sends it. */
export type ServerRow = MessageSummary;

/**
 * What every message row shows, whatever its source. The row's identity is NOT here: a server row
 * carries only its `uid` (its folder page or unified list says where it lives); a list row carries
 * either a `ref` (live) or a display-only location (see `ListRow`).
 */
export type RowFields = Omit<ServerRow, "uid">;

/** A row of a unified list or search, as the backend sends it. */
export type UnifiedRow = UnifiedMessage;

/** One page of a folder listing with UI-only row metadata (`hasAttachments`). */
export type MessagePage = Omit<GeneratedMessagePage, "messages"> & {
  messages: ServerRow[];
};

/** One page of a unified inbox or search listing with UI-only row metadata (`hasAttachments`). */
export type UnifiedPage = Omit<GeneratedUnifiedPage, "messages"> & {
  messages: UnifiedRow[];
};

/** Conversation metadata attached to a live row when conversation grouping is active. */
export interface ConversationMeta {
  key: ThreadKey;
  source: ThreadSource;
  count: number;
  members: MessageRef[];
  complete: boolean;
}

/** A message row that actions may target: it has the one identity of a message. */
export interface LiveRow extends RowFields {
  state: "live";
  /** `refKey(ref)`: the row id and the cache key. */
  id: string;
  ref: MessageRef;
  conversation?: ConversationMeta;
}

/**
 * A row that is shown but never acted on: it comes from the local header index (`source: "index"`; the
 * server list replaces it) or its list carried no generation (`"unbound"`). It names its location only
 * for display (the account chip); it has no `ref`, so no action can take it by mistake.
 */
export interface DisplayRow extends RowFields {
  state: "display";
  source: "index" | "unbound";
  /** `refKey` of the same message when its generation is known, so the live row replaces it in place. */
  id: string;
  accountId: string;
  folder: string;
  uid: number;
  uidValidity: number | null;
}

/** One row of the list on screen. */
export type ListRow = LiveRow | DisplayRow;

/** Per-account offsets for "Load more" in the unified inbox (Rust `Cursor`). */
export type UnifiedCursor = Record<string, number>;

/** Where a draft lives: a draft is a message, so it is identified by a `MessageRef`. */
export type DraftRef = MessageRef;

/** Outcome of moving one message to another account (accepts frontend-synthesized `ErrorReason` when IPC itself fails). */
export type MoveResult = Omit<BackendMoveResult, "reason"> & {
  reason?: ErrorReason;
};

/** Which messages a default signature applies to. */
export type SignatureDefaultKind = "new" | "reply";

/** The per-account watcher errors after `event`: set on error, cleared otherwise. */
export function applyWatcherStatus(
  errors: Record<string, string>,
  event: WatcherStatusEvent,
): Record<string, string> {
  const next = { ...errors };
  if (event.state === "error") next[event.accountId] = event.error || "Unknown error";
  else delete next[event.accountId];
  return next;
}

/** Stable string identity of a message: use it as the row id and cache key. */
export function refKey(ref: MessageRef): string {
  return JSON.stringify([ref.accountId, ref.folder, ref.uidValidity, ref.uid]);
}

export function sameRef(a: MessageRef | null | undefined, b: MessageRef | null | undefined): boolean {
  return !!a && !!b && refKey(a) === refKey(b);
}

/** Same account, folder and UIDVALIDITY generation (the UID may differ). */
export function sameFolder(a: FolderRef | null | undefined, b: FolderRef | null | undefined): boolean {
  return !!a && !!b && a.accountId === b.accountId && a.folder === b.folder && a.uidValidity === b.uidValidity;
}

/** The folder generation a message ref belongs to. */
export function folderRef(ref: MessageRef): FolderRef {
  return { accountId: ref.accountId, folder: ref.folder, uidValidity: ref.uidValidity };
}

/** The pure identity of anything that carries it flattened (a message detail, a toast event). */
export function refOf(source: MessageRef): MessageRef {
  return { accountId: source.accountId, folder: source.folder, uidValidity: source.uidValidity, uid: source.uid };
}

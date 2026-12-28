// This file is generated from the Rust IPC types by `src-tauri/src/ts_bindings.rs`.
// Do not edit by hand. Regenerate with:
//   MINDY_UPDATE_IPC_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml ipc_types_are_up_to_date

export type BackendErrorKind = "stale_folder" | "confirm_permanent_delete" | "special_folder_missing" | "timeout" | "network" | "auth" | "invalid" | "not_found" | "blocked_attachment" | "too_large" | "refused" | "host_paused" | "host_unresponsive" | "storage";
export type BackendErrorReason = { kind: BackendErrorKind, detail?: string, };
export type FolderRef = { accountId: string, folder: string, uidValidity: number, };
export type MessageRef = { accountId: string, folder: string, uidValidity: number, uid: number, };
export type Security = "tls" | "starttls";
export type ServerConfig = { host: string, port: number, security: Security, };
export type AuthMethod = "password" | "google-oauth" | "microsoft-oauth" | "microsoft-work-oauth";
export type FolderRole = "inbox" | "sent" | "drafts" | "trash" | "junk" | "archive" | "all" | "flagged";
export type SpecialFolders = { trash?: string, junk?: string, drafts?: string, sent?: string, archive?: string, };
export type SpecialFoldersInfo = { mapping: SpecialFolders, detected: SpecialFolders, };
export type Account = { id: string, displayName: string, email: string, 
/**
 * Login name for IMAP and SMTP; usually the email address.
 */
username: string, imap: ServerConfig, smtp: ServerConfig, auth: AuthMethod, 
/**
 * Minutes between new-mail checks (one of [`CHECK_CHOICES`]). `None` is
 * the automatic mode: a live IDLE connection. User-entered setting.
 */
checkMinutes?: number | null, 
/**
 * Folders the user picked by hand for the special roles. Absent roles are
 * detected automatically. Older `accounts.json` files have no such field.
 */
specialFolders?: SpecialFolders, 
/**
 * Which keychain entry holds the account's secret: 0 is the legacy entry
 * named by the account id; n > 0 is `<id>#v<n>`. A password change
 * writes the next version before the settings point at it.
 */
credentialVersion?: number, 
/**
 * The authserv-id under which this account's mail server writes its
 * `Authentication-Results` header. Learned from new INBOX mail the watcher sees, never guessed per
 * message (see `trusted::AuthservLearner`); until it is known no sender counts
 * as verified. Reset when the servers change.
 */
authservId?: string | null, };
export type NewPasswordAccount = { displayName: string, email: string, username: string | null, password: string, imap: ServerConfig, smtp: ServerConfig, };
export type AccountUpdateInput = { id: string, displayName: string, username: string, password: string | null, imap: ServerConfig, smtp: ServerConfig, };
export type Identity = { id: string, displayName: string, email: string, replyTo: string | null, };
export type DiscoverSource = "builtin" | "autoconfig" | "guess";
export type DiscoveredSettings = { source: DiscoverSource, imap: ServerConfig, smtp: ServerConfig, username: string, };
export type Folder = { 
/**
 * Full IMAP mailbox name, used for every operation.
 */
path: string, 
/**
 * Last path segment, for display.
 */
name: string, delimiter: string | null, 
/**
 * Special-use role, when the folder has one.
 */
role: FolderRole | null, selectable: boolean, };
export type FolderSnapshot = { count: number, uidValidity: number, maxUid: number, };
export type FolderStatus = { path: string, unseen: number, total: number, };
export type Address = { name: string | null, email: string, };
export type FlagName = "seen" | "flagged" | "answered";
export type SenderState = { "kind": "verified", domain: string, } | { "kind": "unverified", fromDomain: string | null, } | { "kind": "via", fromDomain: string, viaDomain: string, } | { "kind": "spoofed", shown: string, actual: string, } | { "kind": "unknown" };
export type MessageSummary = { uid: number, subject: string, from: Array<Address>, to: Array<Address>, 
/**
 * RFC 3339 date, when the server reported one.
 */
date: string | null, seen: boolean, flagged: boolean, answered: boolean, hasAttachments: boolean, size: number, 
/**
 * Plain-text snippet of the body (≤ 200 chars); absent when it could not be fetched.
 */
preview?: string, 
/**
 * The receiving server vouched for the sender (`dmarc=pass` for the From
 * organisation, stated by the account's authserv-id) and the folder is not
 * Junk. Settled once, when the listing is fetched, by `SenderCheck`.
 */
senderVerified: boolean, 
/**
 * Message-ID without angle brackets, read from the header block (absent when missing or unsafe).
 */
messageId?: string, 
/**
 * In-Reply-To, same rules as `message_id`.
 */
inReplyTo?: string, 
/**
 * References: the root and the last ten ids when there are more than ten.
 */
references?: Array<string>, 
/**
 * List-Id display value.
 */
listId?: string, 
/**
 * Raw List-Unsubscribe value, truncated to 1024 bytes.
 */
listUnsubscribe?: string, 
/**
 * True when List-Unsubscribe-Post is exactly `List-Unsubscribe=One-Click`.
 */
listUnsubscribeOneClick?: boolean, 
/**
 * Custom IMAP keywords and Gmail label names (system flags and labels excluded).
 */
keywords?: Array<string>, 
/**
 * Gmail thread id (X-GM-THRID); not read in 2.0.
 */
gmThreadId?: number, 
/**
 * The sender state settled when the listing was fetched (see `SenderState`).
 */
senderState?: SenderState, };
export type MessagePage = { folder: string, total: number, page: number, pageSize: number, 
/**
 * UIDVALIDITY of the folder the UIDs belong to, when the server reported it.
 */
uidValidity: number | null, messages: Array<MessageSummary>, 
/**
 * Server match count for a search (a lower bound when `complete` is false).
 */
matches?: number, 
/**
 * Whether a search scanned the entire folder (`false` when stopped at the window or scan cap).
 */
complete?: boolean, };
export type CachedRow = { uid: number, from: Array<Address>, subject: string, date: string | null, seen: boolean, flagged: boolean, answered: boolean, preview?: string, 
/**
 * The sender verdict settled when the row was listed (see `MessageSummary`).
 */
senderVerified: boolean, 
/**
 * Message-ID without angle brackets, at most 255 bytes.
 */
messageId?: string, 
/**
 * In-Reply-To, same rules as `message_id`.
 */
inReplyTo?: string, 
/**
 * References: the root and the last ten ids when there are more than ten.
 */
references?: Array<string>, 
/**
 * List-Id display value, at most 256 bytes.
 */
listId?: string, 
/**
 * Raw List-Unsubscribe value, at most 1024 bytes.
 */
listUnsubscribe?: string, 
/**
 * True when List-Unsubscribe-Post is exactly `List-Unsubscribe=One-Click`.
 */
listUnsubscribeOneClick?: boolean, 
/**
 * Custom keywords and Gmail label names, at most 16 of at most 64 bytes.
 */
keywords?: Array<string>, 
/**
 * Gmail thread id (X-GM-THRID); not read in 2.0.
 */
gmThreadId?: number, 
/**
 * Sender state settled when the row was listed; absent means unknown.
 */
senderState?: SenderState, };
export type CachedPage = { uidValidity: number, messages: Array<CachedRow>, };
export type UnifiedSearchCriterion = "unseen" | "flagged";
export type UnifiedMessage = { accountId: string, folder: string, 
/**
 * UIDVALIDITY of the folder the list was read from; moves are bound to it.
 */
uidValidity: number | null, uid: number, subject: string, from: Array<Address>, to: Array<Address>, 
/**
 * RFC 3339 date, when the server reported one.
 */
date: string | null, seen: boolean, flagged: boolean, answered: boolean, hasAttachments: boolean, size: number, 
/**
 * Plain-text snippet of the body (≤ 200 chars); absent when it could not be fetched.
 */
preview?: string, 
/**
 * The receiving server vouched for the sender (`dmarc=pass` for the From
 * organisation, stated by the account's authserv-id) and the folder is not
 * Junk. Settled once, when the listing is fetched, by `SenderCheck`.
 */
senderVerified: boolean, 
/**
 * Message-ID without angle brackets, read from the header block (absent when missing or unsafe).
 */
messageId?: string, 
/**
 * In-Reply-To, same rules as `message_id`.
 */
inReplyTo?: string, 
/**
 * References: the root and the last ten ids when there are more than ten.
 */
references?: Array<string>, 
/**
 * List-Id display value.
 */
listId?: string, 
/**
 * Raw List-Unsubscribe value, truncated to 1024 bytes.
 */
listUnsubscribe?: string, 
/**
 * True when List-Unsubscribe-Post is exactly `List-Unsubscribe=One-Click`.
 */
listUnsubscribeOneClick?: boolean, 
/**
 * Custom IMAP keywords and Gmail label names (system flags and labels excluded).
 */
keywords?: Array<string>, 
/**
 * Gmail thread id (X-GM-THRID); not read in 2.0.
 */
gmThreadId?: number, 
/**
 * The sender state settled when the listing was fetched (see `SenderState`).
 */
senderState?: SenderState, };
export type UnifiedFailure = { accountId: string, 
/**
 * English diagnostic for logs; the interface words `kind` and `detail`.
 */
error: string, kind: BackendErrorKind, detail?: string, retryAfter?: number, };
export type UnifiedPage = { messages: Array<UnifiedMessage>, 
/**
 * Pass back to continue; `None` when every reachable account is exhausted.
 */
cursor: { [key in string]: number } | null, failures: Array<UnifiedFailure>, 
/**
 * INBOX messages across the accounts that answered.
 */
total: number, 
/**
 * Server match count for a search (a lower bound when `complete` is false).
 */
matches?: number, 
/**
 * Whether a search scanned the entire folder (`false` when stopped at the window or scan cap).
 */
complete?: boolean, };
export type SearchScope = "inboxes" | "all";
export type SearchFilters = { 
/**
 * Sender contains this text.
 */
from: string | null, 
/**
 * Only messages received on or after this day, `YYYY-MM-DD`.
 */
since: string | null, 
/**
 * Approximation: the top-level Content-Type is multipart/mixed.
 */
hasAttachments: boolean, unread: boolean, };
export type AttachmentInfo = { index: number, filename: string, contentType: string, size: number, };
export type RemoteImages = "none" | "blocked" | "shown";
export type CalendarMethod = "request" | "cancel" | "reply" | "publish" | "other";
export type CalendarRsvpStatus = "accepted" | "tentative" | "declined" | "needsAction";
export type CalendarPerson = { name: string | null, email: string, status?: CalendarRsvpStatus, };
export type CalendarInvitation = { uid: string, sequence: number, method: CalendarMethod, summary: string, start: string, end?: string, allDay: boolean, timezone?: string, organizer?: CalendarPerson, attendees: Array<CalendarPerson>, location?: string, description?: string, meetingUrl?: string, };
export type MessageDetail = { subject: string, from: Array<Address>, to: Array<Address>, cc: Array<Address>, replyTo: Array<Address>, date: string | null, messageId: string | null, references: Array<string>, 
/**
 * Sanitized HTML, safe to render in the sandboxed reader frame.
 */
html: string, 
/**
 * Plain-text body, used for quoting replies.
 */
text: string, attachments: Array<AttachmentInfo>, remoteImages: RemoteImages, trackersBlocked: number, seen: boolean, flagged: boolean, senderState: SenderState, calendarInvitation?: CalendarInvitation, 
/**
 * Parsed `List-Unsubscribe` / `List-Unsubscribe-Post` metadata, when present.
 */
unsubscribe?: UnsubscribeInfo, accountId: string, folder: string, uidValidity: number, uid: number, };
export type AttachmentRef = { path: string, };
export type ForwardAttachments = { message: MessageRef, indexes: Array<number>, };
export type OutgoingMessage = { accountId: string, 
/**
 * A configured identity belonging to account_id; absent uses the account sender.
 */
identityId?: string | null, to: Array<string>, cc: Array<string>, bcc: Array<string>, subject: string, 
/**
 * Plain-text body. Ignored when `html` is set (the text alternative is
 * derived from the HTML).
 */
body: string, 
/**
 * Rich-text body; the message is sent as multipart/alternative.
 */
html?: string, inReplyTo: string | null, references: Array<string>, 
/**
 * Files from disk, read at send time.
 */
attachments?: Array<AttachmentRef>, 
/**
 * Attachments of the message being forwarded, fetched from the server.
 */
forwardAttachments?: ForwardAttachments, 
/**
 * Server draft to remove after a successful send; ignored unless it belongs to `account_id`.
 */
draft?: MessageRef | null, 
/**
 * The message this one answers (a reply or reply-all): after a successful
 * send it gets \Answered on the server, bound to its folder generation.
 */
source?: MessageRef | null, };
export type ImipResponse = "accepted" | "tentative" | "declined";
export type ImipReplyInput = { accountId: string, uid: string, sequence: number, summary: string, start: string, end?: string, allDay: boolean, organizerEmail: string, organizerName?: string, response: ImipResponse, inReplyTo?: string, source?: MessageRef | null, };
export type AnsweredOutcome = "stored" | "failed" | "none";
export type SendResult = { answered: AnsweredOutcome, };
export type MoveStatus = "moved" | "copiedOnly" | "markedDeleted" | "removalUnconfirmed" | "failed";
export type BackendMoveResult = { uid: number, status: MoveStatus, 
/**
 * Why it did not complete, as typed data (`None` when it moved).
 */
reason?: BackendErrorReason, undo?: number, };
export type DeleteOutcome = "trashed" | "deleted";
export type DeleteResult = { outcome: DeleteOutcome, undo?: number, };
export type UndoRefusal = "folderChanged";
export type UndoOutcome = { restored: number, skipped: number, refused?: UndoRefusal, };
export type DraftSaved = { 
/**
 * The new draft; absent when the server did not let us identify it with certainty.
 */
draft: MessageRef | null, 
/**
 * Whether the previous draft was removed (false when none, or kept for safety).
 */
previousRemoved: boolean, };
export type DraftDetail = { draft: MessageRef, message: MessageDetail, bcc: Array<Address>, inReplyTo: string | null, identityId: string | null, };
export type AttachmentFile = { path: string, name: string, size: number, };
export type Signature = { 
/**
 * Empty when creating; the store assigns one.
 */
id: string, name: string, html: string, };
export type ImageFailureKind = "not_supported" | "content_mismatch" | "unreadable" | "dimensions" | "optimize_failed" | "malformed" | "timeout" | "network" | "refused" | "too_large" | "size_limit" | "tag_too_large" | "too_many_images";
export type ImageFailure = { url: string, kind: ImageFailureKind, detail?: string, };
export type ImageReplacement = { src: string, replacement: string, };
export type SavedSignature = { imageFailures: Array<ImageFailure>, 
/**
 * Exact `src` changes the save made, to apply to the editor's current document.
 */
replacements: Array<ImageReplacement>, 
/**
 * Empty when creating; the store assigns one.
 */
id: string, name: string, html: string, };
export type SignatureImage = { src: string, width: number, height: number, name: string, };
export type SignatureImageFailure = { signature: string, url: string, kind: ImageFailureKind, detail?: string, };
export type OptimizeSummary = { 
/**
 * Signatures whose HTML changed.
 */
updated: number, 
/**
 * Remote images downloaded and embedded.
 */
embedded: number, 
/**
 * Images re-encoded or downscaled.
 */
optimized: number, failed: Array<SignatureImageFailure>, };
export type SignaturesData = { signatures: Array<Signature>, 
/**
 * Default signature id by account id.
 */
defaults: { [key in string]: string }, 
/**
 * Default signature id by account id for replies and forwards. Files
 * written before this existed have none; their single default applies to
 * replies too (see `read`).
 */
replyDefaults: { [key in string]: string }, };
export type RuleField = "from" | "to" | "subject" | "fromAddress" | "toAddress";
export type RuleOp = "contains" | "equals";
export type RuleMatch = "all" | "any";
export type RuleCondition = { field: RuleField, op: RuleOp, value: string, };
export type RuleAction = { "type": "move", folder: string, } | { "type": "markRead" } | { "type": "flag" } | { "type": "junk" };
export type Rule = { id: string, accountId: string, enabled: boolean, name: string, conditions: Array<RuleCondition>, match: RuleMatch, actions: Array<RuleAction>, stopProcessing: boolean, };
export type RuleProblemKind = "set_flag" | "no_junk_folder" | "find_junk_folder" | "move" | "marked_deleted" | "read_new" | "no_uid_validity" | "unreadable" | "no_id" | "duplicate_id" | "invalid";
export type RuleProblem = { kind: RuleProblemKind, detail?: string, cause?: BackendErrorReason, };
export type InvalidRule = { id: string, accountId: string, name: string, reason: RuleProblem, };
export type RuleList = { rules: Array<Rule>, invalid: Array<InvalidRule>, };
export type ApplyRuleResult = { 
/**
 * Messages that matched the rule.
 */
matched: number, 
/**
 * Matched messages that were moved out of the INBOX.
 */
moved: number, 
/**
 * Matched messages copied elsewhere but only marked deleted in the INBOX.
 */
markedDeleted: number, 
/**
 * What went wrong for the rest (the run is partial when this is not empty).
 */
errors: Array<RuleProblem>, };
export type GeneralSettings = { keepInTray: boolean, autostart: boolean, conversations: boolean, };
export type OpenMessageTarget = { "kind": "message" } & MessageRef | { "kind": "folder", accountId: string, folder: string, };
export type MailtoDraft = { to: Array<string>, cc: Array<string>, bcc: Array<string>, subject: string, body: string, };
export type OsOpenEvent = { "kind": "mailto" } & MailtoDraft | { "kind": "eml", localId: string, fileName: string, };
export type LocalEmlDetail = { localId: string, fileName: string, message: MessageDetail, };
export type NewMailEvent = { accountId: string, };
export type MailChangedEvent = { accountId: string, folder: string, };
export type WatcherState = "connected" | "idle" | "error";
export type WatcherStatusEvent = { accountId: string, state: WatcherState, error?: string, };
export type FolderStatusEvent = { accountId: string, status: FolderStatus, };
export type RateLimitEvent = { accountId: string, retryAtMs?: number, };
export type Contact = { 
/**
 * Mindy id (a UUID). Photos and groups refer to it.
 */
id: string, 
/**
 * vCard UID: stable across export and re-import.
 */
uid: string, 
/**
 * Required, or the first email when empty.
 */
displayName: string, given: string | null, family: string | null, emails: Array<LabeledValue>, phones: Array<LabeledValue>, org: string | null, title: string | null, notes: string | null, 
/**
 * The photo bytes live in their own sealed file.
 */
hasPhoto: boolean, 
/**
 * Group ids. Derived from the groups' members on every save.
 */
groups: Array<string>, source: ContactSource, 
/**
 * Only for online sources (#231).
 */
etag: string | null, 
/**
 * True for online sources until write-back (#231).
 */
readOnly: boolean, 
/**
 * Starred by the user (Favorites). Local to the book until sync (#231).
 */
favorite: boolean, 
/**
 * NICKNAME, at most 200 characters.
 */
nickname?: string, 
/**
 * `YYYY-MM-DD`, or `--MM-DD` when the year is not known.
 */
birthday?: string, 
/**
 * Same form as `birthday`.
 */
anniversary?: string, 
/**
 * The second component of ORG.
 */
department?: string, 
/**
 * ADR, at most 20.
 */
addresses?: Array<PostalAddress>, 
/**
 * URL, at most 20; http or https only.
 */
websites?: Array<LabeledValue>, 
/**
 * IMPP (Teams, Skype and the like), at most 20. `label` is the service.
 */
handles?: Array<LabeledValue>, 
/**
 * RELATED, at most 20.
 */
related?: Array<RelatedPerson>, updated: string, };
export type LabeledValue = { 
/**
 * For example "work"; at most 32 characters.
 */
label: string, value: string, };
export type PostalAddress = { 
/**
 * For example "home" or "work"; at most 32 characters.
 */
label: string, street?: string, city?: string, region?: string, postalCode?: string, country?: string, };
export type RelatedPerson = { 
/**
 * For example "spouse" or "manager"; at most 32 characters.
 */
label: string, 
/**
 * At most 200 characters.
 */
name: string, };
export type ContactSource = { "kind": "local" } | { "kind": "imported", format: string, } | { "kind": "online", sourceId: string, };
export type Group = { id: string, name: string, 
/**
 * Contact ids; at most `GROUP_MEMBERS`.
 */
members: Array<string>, };
export type Frequency = { sent: number, last: string, };
export type AddressBook = { contacts: Array<Contact>, groups: Array<Group>, frequency: Record<string, Frequency>, };
export type ContactSettings = { 
/**
 * Offer to add the recipients of a reply to the address book.
 */
addOnReply: boolean, 
/**
 * Count the addresses of each sent message for suggestions. Switching it off clears the counts.
 */
countRecipients: boolean, 
/**
 * ISO 3166 code (two capital letters) for phone numbers without a country,
 * used by the WhatsApp and tel: links. Argentina by default.
 */
defaultCountry: string, };
export type PhotoInput = { "kind": "keep" } | { "kind": "remove" } | { "kind": "upload", dataBase64: string, };
export type VcardVersion = "3.0" | "4.0";
export type VcardExported = { written: number, };
export type ImportFormat = "vcard" | "google" | "outlook";
export type ProblemCode = "missing_end" | "no_name" | "invalid_value" | "invalid" | "bad_photo" | "photo_too_large" | "bad_birthday";
export type DuplicateAction = "merge" | "skip" | "keep_both";
export type RowStatus = "new" | "duplicate" | "dropped";
export type PreviewRow = { 
/**
 * Position in the import: the key of a per-row decision.
 */
index: number, 
/**
 * The card number (vCard) or the line (CSV) in the file.
 */
line: number, status: RowStatus, problem: ProblemCode | null, name: string, email: string | null, 
/**
 * The existing contact a duplicate matches.
 */
matches: string | null, };
export type ImportPreview = { 
/**
 * Opaque: names the session that holds the rows until commit or cancel.
 */
importId: string, format: ImportFormat, 
/**
 * Every card or row read, kept or dropped.
 */
total: number, 
/**
 * Rows that would be new contacts with the default choice.
 */
newCount: number, 
/**
 * Rows that match an existing contact (or an earlier row of the file).
 */
duplicateCount: number, 
/**
 * Rows with a problem, kept or dropped.
 */
problemCount: number, rows: Array<PreviewRow>, 
/**
 * True when `rows` stops at [`PREVIEW_ROWS`].
 */
rowsTruncated: boolean, };
export type RowProblem = { line: number, problem: ProblemCode, };
export type RowDecision = { index: number, action: DuplicateAction, };
export type ImportSummary = { imported: number, merged: number, skipped: number, 
/**
 * The rows that were not imported, up to [`PROBLEM_LIST`].
 */
failed: Array<RowProblem>, failedCount: number, 
/**
 * Photos that could not be stored. Their contacts were still written, without a photo.
 */
photosFailed: number, };
export type ThreadKey = { "kind": "gmail", threadId: string, } | { "kind": "server", root: string, } | { "kind": "single", uid: number, };
export type ThreadSource = "threadrefs" | "gmailthrid" | "headerfallback" | "single";
export type ConversationRow = { key: ThreadKey, source: ThreadSource, 
/**
 * Newest member in this folder.
 */
latest: CachedRow, 
/**
 * Recipients of the newest member, when it was fetched in this listing (never stored in the index).
 */
to?: Array<Address>, 
/**
 * Whether the newest member has attachments, when it was fetched in this listing.
 */
hasAttachments?: boolean, count: number, 
/**
 * True when any member in this folder is unread.
 */
unread: boolean, 
/**
 * Members in this folder, newest first.
 */
members: Array<MessageRef>, 
/**
 * False when the cached folder window may have cut earlier ancestors.
 */
complete: boolean, };
export type ConversationCursor = { date: string | null, uid: number, key: ThreadKey, };
export type ConversationPage = { rows: Array<ConversationRow>, next: ConversationCursor | null, };
export type ConversationAction = "markRead" | "markUnread" | "flag" | "unflag" | "move" | "archive" | "delete" | "junk";
export type ConversationActionResult = { applied: number, folder: FolderRef, undo?: number, };
export type UnsubscribeInfo = { 
/**
 * First valid `https://` URI from `List-Unsubscribe`, if any.
 */
httpsUrl?: string, 
/**
 * Destination host of `https_url`, shown in confirmation dialogs.
 */
httpsHost?: string, 
/**
 * First valid `mailto:` target from `List-Unsubscribe`, if any.
 */
mailto?: MailtoDraft, 
/**
 * True when `List-Unsubscribe-Post: List-Unsubscribe=One-Click` is present
 * alongside a valid `https://` URI.
 */
oneClick: boolean, 
/**
 * True when Mindy allows in-app one-click POST for this message: requires
 * `one_click`, not in Junk, and a verified sender (`SenderState::Verified`).
 */
oneClickAllowed: boolean, };
export type SubscriptionGroup = { 
/**
 * Stable group identifier (`<accountId>::list:<id>` or `<accountId>::from:<email>`).
 */
key: string, accountId: string, 
/**
 * Display name (List-Id description, sender display name, or sender email).
 */
name: string, 
/**
 * Primary sender email address (lowercase).
 */
senderEmail: string, 
/**
 * Raw `List-Id` value when grouped by `List-Id`.
 */
listId?: string, 
/**
 * Number of indexed messages in this group.
 */
messageCount: number, 
/**
 * RFC 3339 date of the newest message in this group, if known.
 */
latestDate?: string, 
/**
 * Newest indexed message in this group (used as the target for one-click unsubscribe).
 */
sampleMessage: MessageRef, 
/**
 * Parsed unsubscribe metadata from the newest message carrying `List-Unsubscribe`.
 */
unsubscribe?: UnsubscribeInfo, 
/**
 * True when the sender already has an enabled Junk block rule in this account.
 */
blocked: boolean, };
export type SubscriptionsList = { groups: Array<SubscriptionGroup>, indexEnabled: boolean, };
export type BlockSenderResult = { rule: Rule, created: boolean, };
export type SweepPreview = { accountId: string, senderEmail: string, 
/**
 * Exact count of matching messages found on the server.
 */
totalCount: number, 
/**
 * Matching messages bound to their folder UIDVALIDITY, newest first.
 */
messages: Array<MessageRef>, 
/**
 * False if a very large folder hit the IMAP search scan cap.
 */
complete: boolean, };
export type SweepAction = { "kind": "delete" } | { "kind": "move", targetFolder: string, };
export type SweepResult = { affected: number, keptLatest: boolean, };

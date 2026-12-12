// Canonical English (en) message catalogue.
// Every other locale must satisfy `Catalogue` (exact key & entry-shape parity) and match placeholders (tested in i18n.test.ts).

export type PluralMessage = Partial<Record<Intl.LDMLPluralRule, string>> & { readonly other: string };
export type MessageEntry = string | PluralMessage;

export const en = {
  // Common
  "common.undo": "Undo",

  // Dates
  "date.today": "Today",
  "date.yesterday": "Yesterday",
  "date.week": "This week",
  "date.month": "This month",
  "date.none": "No date",

  // Folder roles
  "folder.role.inbox": "Inbox",
  "folder.role.drafts": "Drafts",
  "folder.role.sent": "Sent",
  "folder.role.archive": "Archive",
  "folder.role.all": "All mail",
  "folder.role.spam": "Spam",
  "folder.role.junk": "Junk",
  "folder.role.trash": "Trash",

  // Unified views
  "unified.title.unseen": "Unread",
  "unified.title.flagged": "Flagged",
  "unified.title.search": "Search results",
  "unified.title.all": "All inboxes",

  // Themes
  "theme.light": "Light",
  "theme.dark": "Dark",
  "theme.brisa": "Brisa",
  "theme.aire": "Aire",
  "theme.cristal": "Cristal",
  "theme.system": "System",

  // Check intervals
  "checkInterval.auto": "Automatic (instant)",
  "checkInterval.1": "Every 1 min",
  "checkInterval.3": "Every 3 min",
  "checkInterval.5": "Every 5 min",
  "checkInterval.10": "Every 10 min",

  // Accounts settings
  "account.error.displayName": "Enter a name.",
  "account.error.username": "Enter the username.",
  "account.error.imapHost": "Enter the IMAP server.",
  "account.error.smtpHost": "Enter the SMTP server.",
  "account.error.port": "Port must be 1–65535.",
  "account.error.passwordAgain": "Enter the password again to use a different server.",
  "account.provider.google": "Google · sign-in with Google",
  "account.provider.microsoft": "Microsoft · sign-in with Microsoft",

  // Sending & undo
  "send.quitWait": "A message is sending. Wait 5 seconds and try quitting again.",
  "send.pending": "This message is being sent.",
  "send.failedReopened": "Could not send the message: {reason}. It is open again so you can send or save it.",
  "send.undoCountdown": "Sending in {seconds} s",

  // Compose & formatting
  "compose.uncertainDelivery": "Delivery may have succeeded. Check Sent before retrying.",
  "compose.title.new": "New message",
  "compose.title.reply": "Reply",
  "compose.title.replyAll": "Reply all",
  "compose.title.forward": "Forward",
  "compose.draft.imagesBlocked": "Remote images in this draft are hidden. Show them or remove them to save.",
  "compose.draft.noUidplusKept": "This server does not support UIDPLUS, so earlier copies of the draft are kept in Drafts.",
  "compose.draft.discardKept": "The saved draft was kept in Drafts: the server lacks UIDPLUS or the folder changed.",
  "compose.draft.deleteFailed": "Could not delete the draft: {reason}",
  "compose.error.recipientRequired": "Add at least one recipient.",
  "compose.error.invalidAddresses": {
    one: "Check this address: {addresses}",
    other: "Check these addresses: {addresses}",
  },
  "compose.error.toRequired": "Add at least one recipient in To.",
  "compose.error.attachmentsOverLimit": "Attachments total {size}; the limit is 25 MB.",
  "compose.error.attachmentsReadback": "Could not read the attachments back from the saved draft. The message was not sent.",
  "compose.quote.someone": "someone",
  "compose.quote.headerWithDate": "On {when}, {sender} wrote:",
  "compose.quote.header": "{sender} wrote:",
  "compose.forward.from": "From",
  "compose.forward.date": "Date",
  "compose.forward.subject": "Subject",
  "compose.forward.to": "To",
  "compose.forward.banner": "Forwarded message",

  // Message actions
  "message.noSubject": "(no subject)",

  // Delete confirmations & summaries
  "delete.confirm.title": "Delete permanently?",
  "delete.confirm.message": {
    one: "Permanently delete {count} message. This can't be undone.",
    other: "Permanently delete {count} messages. This can't be undone.",
  },
  "delete.confirm.alsoMoved": {
    one: "The other {count} will be moved to Trash.",
    other: "The other {count} will be moved to Trash.",
  },
  "delete.confirm.button": "Delete {count}",
  "delete.toast.deleted": {
    one: "Message deleted permanently",
    other: "{count} messages deleted permanently",
  },
  "delete.toast.trashed": {
    one: "Moved to Trash",
    other: "{count} messages moved to Trash",
  },
  "delete.summary.deleted": "{count} messages deleted permanently",
  "delete.summary.trashed": "{count} messages moved to Trash",
  "delete.summary.withFailed": "{base}; {failed} could not be deleted",
  "delete.summary.mixed": "{trashed} messages moved to Trash; {permanent} deleted permanently",

  // Drag & cross-account move
  "drag.badge": {
    one: "Move {count} email",
    other: "Move {count} emails",
  },
  "crossMove.moved": {
    one: "1 message moved to {target}",
    other: "{count} messages moved to {target}",
  },
  "crossMove.copiedOnly": "{count} copied only, the originals were kept{why}",
  "crossMove.markedDeleted": "{count} copied, but the server did not remove the original (it is marked deleted)",
  "crossMove.removalUnconfirmed": "{count} copied, but removing the original could not be confirmed (check the source folder)",
  "crossMove.failed": "{count} failed{why}",
  "crossMove.progress": "Moving message {done} of {total}…",

  // Spam
  "spam.toast.reported": {
    one: "Reported as spam and moved to Junk",
    other: "{count} messages reported as spam and moved to Junk",
  },
  "spam.toast.notSpam": {
    one: "Marked as not spam and moved to the Inbox",
    other: "{count} messages marked as not spam and moved to the Inbox",
  },

  // Folder management
  "folder.delete.confirm": "Delete folder “{folder}” from {account}? Its contents may be permanently deleted from the server. This cannot be undone.",
  "folder.delete.subfolders": "It also contains subfolders, which will be deleted with it.",
  "folder.name.empty": "Enter a name.",
  "folder.name.invalidChars": "The name contains characters that are not allowed.",
  "folder.name.containsDelimiter": "The name cannot contain “{delimiter}”.",
  "folder.empty.allMessages": "all the messages",
  "folder.empty.messageCount": {
    one: "{count} message",
    other: "{count} messages",
  },
  "folder.empty.confirm": "Permanently delete {target} in “{folder}” from {account}? This cannot be undone.",

  // Special folders
  "specialFolder.question.trash": "We could not find the Trash folder of {email}. Choose which one it is.",
  "specialFolder.question.junk": "We could not find the Junk folder of {email}. Choose which one it is.",
  "specialFolder.question.drafts": "We could not find the Drafts folder of {email}. Choose which one it is.",
  "specialFolder.question.sent": "We could not find the Sent folder of {email}. Choose which one it is.",
  "specialFolder.question.archive": "We could not find the Archive folder of {email}. Choose which one it is.",
  "specialFolder.cancelled": "Cancelled: no {role} folder was chosen.",
  "specialFolder.duplicate": "“{path}” cannot be used for more than one role ({roles}). Choose a different folder for each.",

  // Rules
  "rules.field.from": "sender",
  "rules.field.to": "recipient",
  "rules.field.subject": "subject",
  "rules.field.fromAddress": "sender address",
  "rules.field.toAddress": "recipient address",
  "rules.op.equals": "is",
  "rules.op.contains": "contains",
  "rules.action.move": "move to {folder}",
  "rules.action.markRead": "mark as read",
  "rules.action.flag": "flag",
  "rules.action.junk": "mark as junk",
  "rules.joiner.all": " and ",
  "rules.joiner.any": " or ",
  "rules.describe": "If {conditions}: {actions}",
  "rules.applied.none": "No existing messages matched this rule.",
  "rules.applied.summary": {
    one: "Rule applied to {count} existing message ({moved} moved).",
    other: "Rule applied to {count} existing messages ({moved} moved).",
  },
  "rules.applied.markedDeleted": " {count} copied but still marked as deleted in the Inbox.",
  "rules.applied.errors": " Some actions failed: {reason}",

  // Mail flows: accounts
  "mail.account.added": "Added {email}",
  "mail.account.removeFailed": "Could not remove account: {reason}",
  "mail.account.indexDeleteFailed": "The account was removed, but its local header index could not be deleted; it will be retried at startup.",
  "mail.account.removed": "Removed {email}",

  // Mail flows: actions
  "mail.actions.syncFailed": "The folder could not be synced, so nothing was changed. Try again when you are online.",
  "mail.actions.listChanged": "The list changed before this ran, so nothing was changed.",
  "mail.actions.markReadFailed": "Could not mark as read: {reason}",
  "mail.actions.markUnreadFailed": "Could not mark as unread: {reason}",
  "mail.actions.flagFailed": "Could not flag messages: {reason}",
  "mail.actions.unflagFailed": "Could not unflag messages: {reason}",
  "mail.actions.deleteFailed": "Could not delete messages in {folder} ({accountId}): {reason}",
  "mail.actions.deleteCancelled": "Nothing was deleted: no Trash folder was chosen.",
  "mail.actions.spamCancelled": "Nothing was moved: no Junk folder was chosen.",
  "mail.actions.updateFailed": "Could not update messages in {folder} ({accountId}): {reason}",
  "mail.actions.foldersLoadFailed": "Could not load folders for account {accountId}: {reason}. Retry loading folders.",
  "mail.actions.noArchiveFolder": "No archive folder advertised for account {accountId}. Configure a archive folder on the server and refresh folders.",
  "mail.actions.noJunkFolder": "No junk folder advertised for account {accountId}. Configure a junk folder on the server and refresh folders.",
  "mail.actions.invalidDestination": "Select messages and a valid destination folder.",
  "mail.actions.listChangedRefresh": "The list changed; refresh and try again.",
  "mail.actions.moveFailed": "Could not move messages in {folder} ({accountId}): {reason}",
  "mail.actions.movedTo": "Moved to {folder}",

  // Mail flows: compose
  "mail.compose.unsentQueued": "A message that was not sent will open when you close this one.",
  "mail.compose.closeBeforeDraft": "Close the message you are writing before opening a draft.",
  "mail.compose.openDraftFailed": "Could not open the draft: {reason}",
  "mail.compose.sent": "Message sent",
  "mail.compose.sentNotAnswered": "Sent, but the original message could not be marked as replied.",

  // Mail flows: list
  "mail.list.loadMoreFailed": "Could not load more messages: {reason}",

  // Mail flows: preferences
  "mail.prefs.soundFailed": "Could not change the notification sound: {reason}",
  "mail.prefs.notificationsFailed": "Could not change notifications: {reason}",
  "mail.prefs.checkIntervalFailed": "Could not change how often mail is checked: {reason}",
  "mail.prefs.toastDeleteFailed": "Could not delete the message from the notification: {reason}",
  "mail.prefs.toastFlagFailed": "Could not flag the message from the notification: {reason}",
  "mail.prefs.toastReplyFailed": "Could not reply to the message from the notification: {reason}",

  // Mail flows: reader
  "mail.reader.staleDetail": "The message changed on the server; the list was refreshed.",
  "mail.reader.keepUnreadFailed": "Could not keep the message unread: {reason}",
  "mail.reader.loadImagesFailed": "Could not load images: {reason}",
  "mail.reader.loadTrustedFailed": "Could not load trusted senders: {reason}",
  "mail.reader.trustFailed": "Could not trust sender: {reason}",
  "mail.reader.trusted": "Images from {email} will be shown",
  "mail.reader.untrustFailed": "Could not remove the senders: {reason}",
  "mail.reader.attachmentSaved": "Saved to {path}",
  "mail.reader.attachmentSaveFailed": "Could not save attachment: {reason}",
  "mail.reader.attachmentPreparing": "Preparing attachment…",
  "mail.reader.attachmentOpenFailed": "Could not open attachment: {reason}",

  // Mail flows: signatures
  "mail.signatures.loadFailed": "Could not load signatures: {reason}",
  "mail.signatures.deleteFailed": "Could not delete signature: {reason}",
  "mail.signatures.deleted": "Deleted “{name}”",

  // Errors: invalid detail codes
  "error.invalid.account_exists": "That account is already added.",
  "error.invalid.account_changed": "This account changed meanwhile. Review it and save again.",
  "error.invalid.account_order": "The new account order is not valid. Refresh and try again.",
  "error.invalid.display_name_required": "Enter a display name.",
  "error.invalid.email_invalid": "Enter a valid email address.",
  "error.invalid.password_required": "Enter the password.",
  "error.invalid.password_again": "Enter the password again to use a different server.",
  "error.invalid.google_sign_in": "Google accounts sign in with Google.",
  "error.invalid.microsoft_sign_in": "Microsoft accounts sign in with Microsoft.",
  "error.invalid.username_required": "Enter the username.",
  "error.invalid.server_host_required": "Enter the server host.",
  "error.invalid.server_port_required": "Enter the server port.",
  "error.invalid.special_folder_duplicate": "Each special folder needs a different folder.",
  "error.invalid.special_folder_unknown": "That folder doesn't exist in this account.",
  "error.invalid.special_folder_contested": "This folder is assigned to more than one special role. Fix the special folders first.",
  "error.invalid.folder_invalid": "That folder name isn't valid.",
  "error.invalid.folder_protected": "That folder is protected or doesn't exist.",
  "error.invalid.folder_exists": "A folder with that name already exists.",
  "error.invalid.folder_server": "This server doesn't support that folder change.",
  "error.invalid.folder_into_itself": "A folder can't be moved into itself.",
  "error.invalid.folder_same": "Choose a different folder.",
  "error.invalid.messages_one_folder": "Choose messages from a single folder.",
  "error.invalid.rule_account": "A rule needs an account.",
  "error.invalid.rule_name": "Give the rule a name (up to 100 characters).",
  "error.invalid.rule_conditions": "A rule needs between 1 and 10 conditions.",
  "error.invalid.rule_condition_value": "Every condition needs a value (up to 256 characters).",
  "error.invalid.rule_actions": "A rule needs between 1 and 10 actions.",
  "error.invalid.rule_move_folder": "Choose the folder to move to.",
  "error.invalid.rule_limit": "This account has too many rules.",
  "error.invalid.rule_order": "The new rule order is not valid. Refresh and try again.",
  "error.invalid.identity_name": "That sender name isn't valid.",
  "error.invalid.identity_address": "That sender address isn't valid.",
  "error.invalid.identity_reply_to": "That reply-to address isn't valid.",
  "error.invalid.search_empty": "Type something to search for or choose a filter.",
  "error.invalid.search_date": "The date filter must look like 2025-07-01.",
  "error.invalid.attachments_too_big": "The attachments are too large to send.",
  "error.invalid.signature_too_big": "The signature is too large.",
  "error.invalid.check_minutes": "Choose 1, 3, 5 or 10 minutes.",
  "error.invalid.rule_not_found": "That rule no longer exists.",
  "error.invalid.identity_not_found": "That sender identity no longer exists.",
  "error.invalid.sender_invalid": "The sender address isn't valid.",
  "error.invalid.recipient_invalid": "One of the recipients isn't a valid address.",
  "error.invalid.recipient_required": "Add at least one recipient.",
  "error.invalid.server_name_invalid": "That server name isn't valid.",
  "error.invalid.folder_not_emptyable": "Only Trash and Junk can be emptied.",
  "error.invalid.message_in_trash": "The message is already in the Trash.",
  "error.invalid.attachment_not_found": "That attachment no longer exists.",
  "error.invalid.attachment_unreadable": "Can't attach that file.",
  "error.invalid.browser_open": "Couldn't open the browser.",
  "error.invalid.draft_foreign_account": "That draft belongs to another account; it was kept.",
  "error.invalid.draft_not_in_folder": "That message isn't in this account's Drafts folder.",
  "error.invalid.signature_name_required": "Give the signature a name.",
  "error.invalid.signature_name_too_long": "The signature name is too long.",
  "error.invalid.image_unreadable": "That image can't be read.",
  "error.invalid.image_too_big": "That image is too large.",
  "error.invalid.image_unsupported": "Use a PNG, JPEG, GIF or WebP image.",
  "error.invalid.save_location": "Can't save to that location.",
  "error.invalid.open_failed": "Couldn't open the file.",
  "error.invalid.notification_failed": "Couldn't show the notification.",
  "error.invalid.signature_not_found": "That signature no longer exists.",
  "error.invalid.signature_default_kind": "That default type isn't valid.",
  "error.invalid.language_unsupported": "That language isn't supported.",

  // Errors: network details
  "error.network.no_answer": "The server didn't answer. Check the server name, the port and your connection.",
  "error.network.refused": "The server refused the connection. Check the port and the security setting.",
  "error.network.reset": "The connection to the server was interrupted. Try again.",
  "error.network.tls": "The secure connection could not be established. Check the security setting and the server's certificate.",

  // Errors: refused details
  "error.refused.needs_uidplus": "This server doesn't support UIDPLUS, which Mindy needs to do this safely.",
  "error.refused.needs_move": "This server doesn't support moving messages between folders.",
  "error.refused.needs_move_or_uidplus": "This server supports neither MOVE nor UIDPLUS, so Mindy can't move messages safely.",
  "error.refused.needs_special_use": "This server doesn't say which folder is which, so choose the special folders yourself.",

  // Errors: not_found details
  "error.notFound.message": "That message no longer exists.",
  "error.notFound.identity": "That sender identity no longer exists.",

  // Errors: blocked_attachment details
  "error.blocked.antivirus": "Your antivirus blocked this file.",
  "error.blocked.policy": "Windows security policy blocked this file.",
  "error.blocked.windows": "Windows blocked this file.",
  "error.blocked.unverified": "The file couldn't be verified, so it was removed.",
  "error.blocked.undeletable": "Blocked, and Mindy couldn't remove it. Delete it manually.",
  "error.blocked.dangerous_type": "This file type can run code, so Mindy won't open it.",

  // Errors: signature image failures
  "error.image.not_supported_detail": "Images of type {detail} aren't supported.",
  "error.image.not_supported": "That image type isn't supported.",
  "error.image.content_mismatch": "The file isn't the kind of image it claims to be.",
  "error.image.unreadable": "The image can't be read.",
  "error.image.dimensions": "The image dimensions are not valid.",
  "error.image.optimize_failed": "The image couldn't be optimized.",
  "error.image.malformed": "The image address isn't valid.",
  "error.image.timeout": "The image took too long to download.",
  "error.image.network": "The image couldn't be downloaded.",
  "error.image.refused": "The image server refused the download.",
  "error.image.too_large": "The image is too large.",
  "error.image.size_limit": "The signature has too much image data.",
  "error.image.tag_too_large": "An image tag is too large.",
  "error.image.too_many_images_detail": "The signature has too many images ({detail}).",
  "error.image.too_many_images": "The signature has too many images.",
  "error.image.httpRemoved": "Images over http:// are removed when the signature is saved.",

  // Errors: batch qualifiers
  "error.qualifier.not_attempted": "Not attempted because an earlier step stopped.",
  "error.qualifier.copy_unconfirmed": "The connection broke while the copy was being stored; it may exist.",

  // Errors: rule problems
  "error.rule.set_flag": "Couldn't mark the messages.",
  "error.rule.no_junk_folder": "This account has no Junk folder.",
  "error.rule.find_junk_folder": "Couldn't look up the Junk folder.",
  "error.rule.move_detail": 'Couldn\'t move the messages to "{detail}".',
  "error.rule.move": "Couldn't move the messages.",
  "error.rule.marked_deleted_detail": 'The messages were copied to "{detail}" but are still in the Inbox, marked as deleted.',
  "error.rule.marked_deleted": "The messages were copied but are still in the Inbox, marked as deleted.",
  "error.rule.read_new": "Couldn't read the new messages.",
  "error.rule.no_uid_validity": "The server didn't identify the folder, so nothing was changed.",
  "error.rule.unreadable": "This rule can't be read.",
  "error.rule.no_id": "This rule has no identifier.",
  "error.rule.duplicate_id": "Another rule has the same identifier.",

  // Errors: top-level kinds
  "error.stale_folder": "The folder changed on the server. Refresh the list and try again.",
  "error.confirm_permanent_delete": "This would delete messages permanently. Confirm to continue.",
  "error.special_folder_missing": "Mindy doesn't know which folder is your {role}. Choose one in the account settings.",
  "error.timeout": "The server took too long to answer. Try again.",
  "error.network": "Could not reach the server. Check your connection.",
  "error.auth": "Sign-in failed. Check your credentials.",
  "error.invalid": "That request isn't valid.",
  "error.not_found": "It no longer exists.",
  "error.blocked_attachment": "This attachment was blocked for your safety.",
  "error.too_large": "This is too large to open.",
  "error.refused": "The server refused the request.",
  "error.host_paused": "Mindy paused connections to {host} so it doesn't get blocked. Try again later.",
  "error.host_paused_default_host": "the server",
  "error.host_unresponsive": "The server isn't responding. Your IP may be blocked by the host's firewall.",
  "error.storage": "Mindy couldn't save your data on this device.",
  "error.update_failed.install": "The update could not be installed.",
  "error.update_failed.check": "Could not check for updates.",
  "error.unknown": "Something went wrong.",

  // Message list (MessageList, MessageRow, MessageListBar)
  "messageList.paneLabel": "Messages",
  "messageList.gridLabel": "Message list",
  "messageList.menuLabel": "Message actions",
  "messageList.noFolders": "No folders",
  "messageList.loading": "Loading…",
  "messageList.loadMore": "Load more",
  "messageList.clearSearch": "Clear search",
  "messageList.error.title": "Couldn’t load messages",
  "messageList.error.retry": "Try again",
  "messageList.state.selectFolder": "Select a folder.",
  "messageList.state.noMatches": "No matches",
  "messageList.state.folderEmpty": "This folder is empty",
  "messageList.state.noLoadedMatch": "No loaded messages match this filter",
  "messageList.state.showAll": "Show all",
  "messageList.menu.markRead": "Mark as read",
  "messageList.menu.markUnread": "Mark as unread",
  "messageList.menu.flag": "Flag",
  "messageList.menu.removeFlag": "Remove flag",
  "messageList.menu.archive": "Archive",
  "messageList.menu.reportSpam": "Report spam",
  "messageList.menu.notSpam": "Not spam",
  "messageList.menu.moveTo": "Move to…",
  "messageList.menu.createRule": "Create rule…",
  "messageList.menu.delete": "Delete",
  "messageList.row.toRecipients": "To: {addresses}",
  "messageList.row.noRecipients": "(no recipients)",
  "messageList.row.noSender": "(No sender)",
  "messageList.row.replied": "Replied",
  "messageList.row.unread": "Unread",
  "messageList.row.flag": "Flag",
  "messageList.row.unflag": "Unflag",
  "messageList.bar.mail": "Mail",
  "messageList.bar.search": "Search",
  "messageList.bar.searchAll": "Search all",
  "messageList.bar.searchAllLabel": "Search all accounts (press Enter)",
  "messageList.bar.searchFolderLabel": "Search this folder (press Enter)",
  "messageList.bar.filterLabel": "Filter messages",
  "messageList.bar.filters": "Filters",
  "messageList.bar.filtersCount": "Filters ({count})",
  "messageList.bar.filterAll": "All",
  "messageList.bar.filterAttachments": "With attachments",
  "messageList.bar.refresh": "Refresh",
  "messageList.bar.syncing": "Syncing…",
  "messageList.bar.retry": "Retry",
  "messageList.bar.unifiedFailed": "Couldn’t reach",
  "messageList.bar.syncFailed": "Could not sync with the server; showing saved headers, read-only.",
  "messageList.bar.showingLoaded": "Showing {shown} of {loaded} loaded · the filter only applies to loaded messages",
  "messageList.bar.results": {
    one: "{count} result",
    other: "{count} results",
  },
  "messageList.bar.resultsFor": {
    one: "{count} result for “{query}”",
    other: "{count} results for “{query}”",
  },
  "messageList.bar.newest": " (newest {max})",
  "messageList.bar.attachmentApprox": "attachment filter is approximate",
  "messageList.bar.newestOfMatches": "Showing the newest {shown} of at least {matched} matches. Narrow the search to see older ones.",
} as const satisfies Record<string, MessageEntry>;

export type AnyMessageKey = keyof typeof en;

export type MessageKey = {
  [K in AnyMessageKey]: (typeof en)[K] extends string ? K : never;
}[AnyMessageKey];

export type PluralKey = {
  [K in AnyMessageKey]: (typeof en)[K] extends string ? never : K;
}[AnyMessageKey];

export type Catalogue = {
  readonly [K in AnyMessageKey]: (typeof en)[K] extends string ? string : PluralMessage;
};

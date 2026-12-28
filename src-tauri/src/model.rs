//! Data shared between the Rust backend and the interface.

use serde::{Deserialize, Serialize};

use crate::calendar::CalendarInvitation;
use crate::error::{AppError, AppResult, invalid};
pub use crate::message_ref::MessageRef;
use crate::trusted::SenderState;

/// How a mail server connection is secured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum Security {
    /// TLS from the first byte (IMAP 993, SMTP 465).
    Tls,
    /// Plain connection upgraded with STARTTLS (IMAP 143, SMTP 587).
    StartTls,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

impl ServerConfig {
    /// The same server with the host's surrounding whitespace removed.
    pub fn trimmed(self) -> Self {
        Self {
            host: self.host.trim().to_string(),
            ..self
        }
    }
}

/// How Mindy signs in to an account. Secrets never live here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum AuthMethod {
    /// Password or app password stored in the OS credential store.
    Password,
    /// Google OAuth 2.0; the refresh token is stored in the OS credential store.
    GoogleOauth,
    /// Microsoft OAuth 2.0 (personal Outlook.com / Hotmail / Live); the refresh token is stored in the OS credential store.
    MicrosoftOauth,
    /// Microsoft 365 work or school OAuth 2.0; the refresh token is stored in the OS credential store.
    MicrosoftWorkOauth,
}

/// Whether a Microsoft OAuth sign-in targets personal MSA accounts or work/school Microsoft 365 accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MicrosoftKind {
    /// Personal Outlook.com, Hotmail, or Live account (`/consumers`).
    #[default]
    Personal,
    /// Work or school Microsoft 365 account (`/organizations`).
    Work,
}

/// An account's settings. This is the only data Mindy persists to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Account {
    pub id: String,
    pub display_name: String,
    pub email: String,
    /// Login name for IMAP and SMTP; usually the email address.
    pub username: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub auth: AuthMethod,
    /// Minutes between new-mail checks (one of [`CHECK_CHOICES`]). `None` is
    /// the automatic mode: a live IDLE connection. User-entered setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_minutes: Option<u32>,
    /// Folders the user picked by hand for the special roles. Absent roles are
    /// detected automatically. Older `accounts.json` files have no such field.
    #[serde(default, skip_serializing_if = "SpecialFolders::is_empty")]
    pub special_folders: SpecialFolders,
    /// Which keychain entry holds the account's secret: 0 is the legacy entry
    /// named by the account id; n > 0 is `<id>#v<n>`. A password change
    /// writes the next version before the settings point at it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub credential_version: u32,
    /// The authserv-id under which this account's mail server writes its
    /// `Authentication-Results` header. Learned from new INBOX mail the watcher sees, never guessed per
    /// message (see `trusted::AuthservLearner`); until it is known no sender counts
    /// as verified. Reset when the servers change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authserv_id: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Account {
    /// The credential-store key of this account's secret at `version`.
    pub fn secret_key_at(&self, version: u32) -> String {
        if version == 0 {
            self.id.clone()
        } else {
            format!("{}#v{version}", self.id)
        }
    }

    /// The credential-store key of the active secret.
    pub fn secret_key(&self) -> String {
        self.secret_key_at(self.credential_version)
    }
}

/// What a folder is for: the one role vocabulary of backend and interface
/// (`inbox`, `sent`, ... on the wire).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "FolderRole"))]
pub enum SpecialRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Junk,
    Archive,
    All,
    Flagged,
}

impl SpecialRole {
    /// The roles a user may map by hand, in display order.
    pub const MAPPABLE: [SpecialRole; 5] = [
        SpecialRole::Trash,
        SpecialRole::Junk,
        SpecialRole::Drafts,
        SpecialRole::Sent,
        SpecialRole::Archive,
    ];

    /// The wire name (also the `detail` of a missing-folder error).
    pub fn code(self) -> &'static str {
        match self {
            SpecialRole::Inbox => "inbox",
            SpecialRole::Sent => "sent",
            SpecialRole::Drafts => "drafts",
            SpecialRole::Trash => "trash",
            SpecialRole::Junk => "junk",
            SpecialRole::Archive => "archive",
            SpecialRole::All => "all",
            SpecialRole::Flagged => "flagged",
        }
    }
}

/// A system flag a message action may set or clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "FlagName"))]
pub enum MessageFlag {
    Seen,
    Flagged,
    Answered,
}

impl MessageFlag {
    /// The wire name (also what a problem report names).
    pub fn code(self) -> &'static str {
        match self {
            MessageFlag::Seen => "seen",
            MessageFlag::Flagged => "flagged",
            MessageFlag::Answered => "answered",
        }
    }

    /// The IMAP system flag.
    pub fn imap(self) -> &'static str {
        match self {
            MessageFlag::Seen => "\\Seen",
            MessageFlag::Flagged => "\\Flagged",
            MessageFlag::Answered => "\\Answered",
        }
    }
}

/// Manual special-folder mapping of one account: full IMAP paths, `None` = automatic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SpecialFolders {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub trash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub junk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub drafts: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub archive: Option<String>,
}

impl SpecialFolders {
    pub fn is_empty(&self) -> bool {
        SpecialRole::MAPPABLE.iter().all(|r| self.get(*r).is_none())
    }

    /// The mapped path of `role`, if the user chose one.
    pub fn get(&self, role: SpecialRole) -> Option<&str> {
        match role {
            SpecialRole::Trash => self.trash.as_deref(),
            SpecialRole::Junk => self.junk.as_deref(),
            SpecialRole::Drafts => self.drafts.as_deref(),
            SpecialRole::Sent => self.sent.as_deref(),
            SpecialRole::Archive => self.archive.as_deref(),
            _ => None,
        }
    }

    /// The roles whose manual path is also the manual path of another role, with that path.
    pub fn conflicts(&self) -> Vec<(SpecialRole, String)> {
        let chosen: Vec<(SpecialRole, &str)> = SpecialRole::MAPPABLE
            .iter()
            .filter_map(|r| self.get(*r).map(|p| (*r, p)))
            .collect();
        chosen
            .iter()
            .filter(|(role, path)| {
                chosen
                    .iter()
                    .any(|(other, p)| other != role && same_mailbox(p, path))
            })
            .map(|(role, path)| (*role, (*path).to_owned()))
            .collect()
    }

    /// Refuses a mapping that gives one folder two roles.
    pub fn ensure_distinct(&self) -> AppResult<()> {
        match self.conflicts().first() {
            None => Ok(()),
            Some((_, path)) => {
                let roles: Vec<&str> = self
                    .conflicts()
                    .iter()
                    .filter(|(_, p)| same_mailbox(p, path))
                    .map(|(r, _)| r.code())
                    .collect();
                Err(AppError::rejected(
                    invalid::SPECIAL_FOLDER_DUPLICATE,
                    format!(
                        "“{path}” cannot be used for more than one role ({}); choose a different folder for each",
                        roles.join(", ")
                    ),
                ))
            }
        }
    }

    /// Sets or clears (`None` or blank) one role; false for a role that cannot be mapped.
    pub fn set(&mut self, role: SpecialRole, path: Option<String>) -> bool {
        let path = path.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
        let slot = match role {
            SpecialRole::Trash => &mut self.trash,
            SpecialRole::Junk => &mut self.junk,
            SpecialRole::Drafts => &mut self.drafts,
            SpecialRole::Sent => &mut self.sent,
            SpecialRole::Archive => &mut self.archive,
            _ => return false,
        };
        *slot = path;
        true
    }
}

/// What the interface needs to edit the mapping: the saved choice and what
/// automatic detection finds (SPECIAL-USE, then names) with no mapping applied.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SpecialFoldersInfo {
    pub mapping: SpecialFolders,
    pub detected: SpecialFolders,
}

/// The periodic check intervals an account may choose, in minutes.
pub const CHECK_CHOICES: [u32; 4] = [1, 3, 5, 10];

/// Input for adding a password account.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct NewPasswordAccount {
    pub display_name: String,
    pub email: String,
    pub username: Option<String>,
    pub password: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
}

impl std::fmt::Debug for NewPasswordAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewPasswordAccount")
            .field("display_name", &self.display_name)
            .field("email", &self.email)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .finish()
    }
}

/// Input for editing an account. `password` is only sent when the user typed
/// a new one; blank or absent keeps the stored secret. The e-mail address and
/// the sign-in method never change.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "AccountUpdateInput"))]
pub struct AccountUpdate {
    pub id: String,
    pub display_name: String,
    pub username: String,
    pub password: Option<String>,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
}

impl std::fmt::Debug for AccountUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountUpdate")
            .field("id", &self.id)
            .field("display_name", &self.display_name)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("imap", &self.imap)
            .field("smtp", &self.smtp)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Folder {
    /// Full IMAP mailbox name, used for every operation.
    pub path: String,
    /// Last path segment, for display.
    pub name: String,
    pub delimiter: Option<String>,
    /// Special-use role, when the folder has one.
    pub role: Option<SpecialRole>,
    pub selectable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MessageSummary {
    pub uid: u32,
    pub subject: String,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    /// RFC 3339 date, when the server reported one.
    pub date: Option<String>,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    // True when the message has at least one non-inline attachment (from BODYSTRUCTURE).
    #[serde(default)]
    pub has_attachments: bool,
    pub size: u32,
    /// Plain-text snippet of the body (≤ 200 chars); absent when it could not be fetched.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub preview: Option<String>,
    /// The receiving server vouched for the sender (`dmarc=pass` for the From
    /// organisation, stated by the account's authserv-id) and the folder is not
    /// Junk. Settled once, when the listing is fetched, by `SenderCheck`.
    #[serde(default)]
    pub sender_verified: bool,
    /// Message-ID without angle brackets, read from the header block (absent when missing or unsafe).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub message_id: Option<String>,
    /// In-Reply-To, same rules as `message_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub in_reply_to: Option<String>,
    /// References: the root and the last ten ids when there are more than ten.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    pub references: Vec<String>,
    /// List-Id display value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub list_id: Option<String>,
    /// Raw List-Unsubscribe value, truncated to 1024 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub list_unsubscribe: Option<String>,
    /// True when List-Unsubscribe-Post is exactly `List-Unsubscribe=One-Click`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(test, ts(as = "Option<bool>", optional))]
    pub list_unsubscribe_one_click: bool,
    /// Custom IMAP keywords and Gmail label names (system flags and labels excluded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(test, ts(as = "Option<Vec<String>>", optional))]
    pub keywords: Vec<String>,
    /// Gmail thread id (X-GM-THRID); not read in 2.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub gm_thread_id: Option<u64>,
    /// The sender state settled when the listing was fetched (see `SenderState`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub sender_state: Option<SenderState>,
}

/// Unread and total message counts of a folder, from IMAP STATUS.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FolderStatus {
    pub path: String,
    pub unseen: u32,
    pub total: u32,
}

/// What the "empty folder" confirmation is bound to: the folder generation
/// (`uidValidity`) and the highest UID (`maxUid`) at confirmation time. The
/// server never reports a folder without UIDVALIDITY here, so both are required.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct FolderSnapshot {
    pub count: u32,
    pub uid_validity: u32,
    pub max_uid: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MessagePage {
    pub folder: String,
    pub total: u32,
    pub page: u32,
    pub page_size: u32,
    /// UIDVALIDITY of the folder the UIDs belong to, when the server reported it.
    pub uid_validity: Option<u32>,
    pub messages: Vec<MessageSummary>,
    /// Server match count for a search (a lower bound when `complete` is false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub matches: Option<u32>,
    /// Whether a search scanned the entire folder (`false` when stopped at the window or scan cap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub complete: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AttachmentInfo {
    pub index: usize,
    pub filename: String,
    pub content_type: String,
    pub size: usize,
}

/// Whether a message had remote images and what happened to them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum RemoteImages {
    /// The message has no remote images.
    None,
    /// It has remote images and they were removed.
    Blocked,
    /// It has remote images and they are kept (approved or trusted sender).
    Shown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct MessageDetail {
    /// The message's identity (`accountId`, `folder`, `uidValidity`, `uid`), flattened
    /// into the object so the interface keeps one ref with the content it read.
    #[serde(flatten)]
    pub message: MessageRef,
    pub subject: String,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub date: Option<String>,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    /// Sanitized HTML, safe to render in the sandboxed reader frame.
    pub html: String,
    /// Plain-text body, used for quoting replies.
    pub text: String,
    pub attachments: Vec<AttachmentInfo>,
    pub remote_images: RemoteImages,
    #[serde(default)]
    pub trackers_blocked: u32,
    pub seen: bool,
    pub flagged: bool,
    #[serde(default)]
    pub sender_state: SenderState,
    // Inline calendar invitation parsed from a text/calendar part or .ics attachment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub calendar_invitation: Option<CalendarInvitation>,
    /// Parsed `List-Unsubscribe` / `List-Unsubscribe-Post` metadata, when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub unsubscribe: Option<crate::subscriptions::UnsubscribeInfo>,
}

/// A message to send.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct OutgoingMessage {
    pub account_id: String,
    /// A configured identity belonging to account_id; absent uses the account sender.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub identity_id: Option<String>,
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    pub subject: String,
    /// Plain-text body. Ignored when `html` is set (the text alternative is
    /// derived from the HTML).
    #[serde(default)]
    pub body: String,
    /// Rich-text body; the message is sent as multipart/alternative.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub html: Option<String>,
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub references: Vec<String>,
    /// Files from disk, read at send time.
    #[serde(default)]
    #[cfg_attr(test, ts(as = "Option<Vec<AttachmentRef>>", optional))]
    pub attachments: Vec<AttachmentRef>,
    /// Attachments of the message being forwarded, fetched from the server.
    #[serde(default)]
    #[cfg_attr(test, ts(optional))]
    pub forward_attachments: Option<ForwardAttachments>,
    /// Server draft to remove after a successful send; ignored unless it belongs to `account_id`.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub draft: Option<DraftRef>,
    /// The message this one answers (a reply or reply-all): after a successful
    /// send it gets \Answered on the server, bound to its folder generation.
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub source: Option<MessageRef>,
}

/// Whether the answered message got its `\Answered` flag after a send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum AnsweredOutcome {
    /// The flag was stored on the server.
    Stored,
    /// The message was sent but the flag could not be stored.
    Failed,
    /// The message answers nothing.
    None,
}

/// What `send_message` returns once the message is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "SendResult"))]
pub struct SendOutcome {
    pub answered: AnsweredOutcome,
}

/// A draft on the server: a message ref into the account's Drafts folder (the
/// UID alone is meaningless, it only identifies a message while UIDVALIDITY is
/// unchanged).
pub type DraftRef = MessageRef;

/// A file on disk to attach.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AttachmentRef {
    pub path: String,
}

/// A file the user picked to attach.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AttachmentFile {
    pub path: String,
    pub name: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub size: u64,
}

/// Attachments to carry over when forwarding: the original message (bound to
/// its folder generation, so another message is never forwarded by mistake)
/// and the attachment indexes as reported by `get_message`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct ForwardAttachments {
    pub message: MessageRef,
    pub indexes: Vec<usize>,
}

/// Whether two mailbox paths name the same mailbox: byte-equal, or both the
/// reserved INBOX name, which IMAP treats case-insensitively.
pub fn same_mailbox(a: &str, b: &str) -> bool {
    a == b || (a.eq_ignore_ascii_case("INBOX") && b.eq_ignore_ascii_case("INBOX"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_and_flags_use_one_wire_vocabulary() {
        for role in [
            SpecialRole::Inbox,
            SpecialRole::Sent,
            SpecialRole::Drafts,
            SpecialRole::Trash,
            SpecialRole::Junk,
            SpecialRole::Archive,
            SpecialRole::All,
            SpecialRole::Flagged,
        ] {
            assert_eq!(serde_json::to_value(role).unwrap(), role.code());
        }
        assert_eq!(MessageFlag::Answered.imap(), "\\Answered");
        for (text, flag) in [
            ("seen", MessageFlag::Seen),
            ("flagged", MessageFlag::Flagged),
            ("answered", MessageFlag::Answered),
        ] {
            assert_eq!(
                serde_json::from_str::<MessageFlag>(&format!("\"{text}\"")).unwrap(),
                flag
            );
            assert_eq!(flag.code(), text);
        }
        // An unknown flag does not even deserialize: no string is ever matched at runtime.
        assert!(serde_json::from_str::<MessageFlag>("\"deleted\"").is_err());
    }

    #[test]
    fn only_the_mappable_roles_can_be_set_by_hand() {
        let mut mapping = SpecialFolders::default();
        assert!(!mapping.set(SpecialRole::Inbox, Some("X".into())));
        assert!(!mapping.set(SpecialRole::All, Some("X".into())));
        for role in SpecialRole::MAPPABLE {
            assert!(mapping.set(role, Some(format!("F-{}", role.code()))));
            assert_eq!(
                mapping.get(role),
                Some(format!("F-{}", role.code()).as_str())
            );
        }
    }

    #[test]
    fn a_summary_carries_the_sender_verdict_to_the_interface() {
        let summary = MessageSummary {
            uid: 1,
            subject: String::new(),
            from: Vec::new(),
            to: Vec::new(),
            date: None,
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: true,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&summary).unwrap()["senderVerified"],
            true
        );
    }

    #[test]
    fn summary_serialises_sender_state_camel_case() {
        let summary = MessageSummary {
            uid: 1,
            sender_state: Some(SenderState::Via {
                from_domain: "example.com".into(),
                via_domain: "sendgrid.net".into(),
            }),
            ..Default::default()
        };
        let value = serde_json::to_value(&summary).unwrap();
        assert_eq!(
            value["senderState"],
            serde_json::json!({
                "kind": "via",
                "fromDomain": "example.com",
                "viaDomain": "sendgrid.net"
            })
        );
    }

    #[test]
    fn debug_output_hides_the_password() {
        let server = ServerConfig {
            host: "h".into(),
            port: 993,
            security: Security::Tls,
        };
        let input = NewPasswordAccount {
            display_name: "Ana".into(),
            email: "ana@example.com".into(),
            username: None,
            password: "hunter2-pw".into(),
            imap: server.clone(),
            smtp: server,
        };
        let out = format!("{input:?}");
        assert!(!out.contains("hunter2-pw"), "{out}");
        assert!(out.contains("<redacted>"), "{out}");
        assert!(out.contains("ana@example.com"), "{out}");
    }
}

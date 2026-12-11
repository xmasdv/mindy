//! Always-online IMAP access. Nothing fetched here is written to disk, except
//! message headers into the encrypted local index (see `cache.rs`) when that
//! is switched on.

use async_imap::imap_proto::{MailboxDatum, Response, Status};
use async_imap::types::{Fetch, Flag, Mailbox, NameAttribute};
use async_imap::{Authenticator, Client, Session};
use futures::TryStreamExt;
use std::cmp::Reverse;
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::cache::{
    CacheSync, Delta, FlagUpdate, FolderIndex, MAX_NEW_FETCH, Presence, newest_new_uids,
};
use crate::compose::FileAttachment;
use crate::drafts::Stream;
use crate::error::{AppError, AppResult, Capability, NetCause, invalid, not_found};
use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{
    Account, Address, AttachmentInfo, Folder, FolderSnapshot, FolderStatus, MessageDetail,
    MessageFlag, MessagePage, MessageSummary, RemoteImages, Security, SpecialFolders, SpecialRole,
    same_mailbox,
};
use crate::notifications::NewMessage;
use crate::paging::offset_sequence;
use crate::sanitize::{sanitize_html_with, text_to_html};

pub type ImapSession = Session<TlsStream<TcpStream>>;

/// What an account signs in with, resolved from the credential store.
pub enum Credential {
    Password(String),
    /// An OAuth 2.0 access token, used with SASL XOAUTH2.
    Bearer(String),
}

struct XOAuth2(String);

impl Authenticator for XOAuth2 {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        self.0.clone()
    }
}

async fn tls_wrap(host: &str, tcp: TcpStream) -> AppResult<TlsStream<TcpStream>> {
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| {
        AppError::rejected(
            invalid::SERVER_NAME_INVALID,
            format!("Invalid server name: {host}"),
        )
    })?;
    crate::tls::connector()
        .connect(name, tcp)
        .await
        .map_err(|e| {
            // A handshake that fails for want of a network keeps that cause; anything else is TLS.
            let cause = match NetCause::of_io(e.kind()) {
                NetCause::Other => NetCause::Tls,
                network => network,
            };
            AppError::network(cause, format!("TLS with {host} failed: {e}"))
        })
}

/// Asks the OS to probe idle connections so a silently dropped link (sleep,
/// NAT timeout) is noticed instead of waiting forever. Best effort.
fn enable_keepalive(tcp: &TcpStream) {
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(std::time::Duration::from_secs(60))
        .with_interval(std::time::Duration::from_secs(30));
    let _ = socket2::SockRef::from(tcp).set_tcp_keepalive(&keepalive);
}

/// Opens an authenticated IMAP session for an account.
pub async fn connect(account: &Account, credential: &Credential) -> AppResult<ImapSession> {
    let host = account.imap.host.as_str();
    let tcp = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        TcpStream::connect((host, account.imap.port)),
    )
    .await
    .map_err(|_| AppError::network(NetCause::NoAnswer, format!("{host} did not answer")))??;
    enable_keepalive(&tcp);

    let stream = match account.imap.security {
        Security::Tls => tls_wrap(host, tcp).await?,
        Security::StartTls => {
            let mut plain = Client::new(tcp);
            plain.read_response().await?.ok_or_else(AppError::closed)?;
            plain.run_command_and_check_ok("STARTTLS", None).await?;
            tls_wrap(host, plain.into_inner()).await?
        }
    };

    let mut client = Client::new(stream);
    // The greeting arrives once per connection: right after the TLS handshake
    // for implicit TLS, but before STARTTLS (already read above) otherwise. A
    // server never sends a second one after the upgrade, so waiting for it
    // would hang until the connect limit.
    if greeting_follows_handshake(&account.imap.security) {
        client.read_response().await?.ok_or_else(AppError::closed)?;
    }

    let session = match credential {
        Credential::Password(password) => client
            .login(&account.username, password)
            .await
            .map_err(|(e, _)| AppError::Auth(error_text(e)))?,
        Credential::Bearer(token) => client
            .authenticate(
                "XOAUTH2",
                XOAuth2(crate::oauth::xoauth2_response(&account.username, token)),
            )
            .await
            .map_err(|(e, _)| AppError::Auth(error_text(e)))?,
    };
    Ok(session)
}

/// Whether the server's greeting is still unread once TLS is up: yes for
/// implicit TLS, no after STARTTLS (the greeting came before the upgrade).
fn greeting_follows_handshake(security: &Security) -> bool {
    matches!(security, Security::Tls)
}

fn error_text(err: async_imap::error::Error) -> String {
    match err {
        async_imap::error::Error::No(m) | async_imap::error::Error::Bad(m) => m,
        other => other.to_string(),
    }
}

/// Decodes a raw header value, including RFC 2047 encoded words.
pub fn decode_header_value(raw: &[u8]) -> String {
    // Line breaks would end the synthetic header early.
    let value: Vec<u8> = raw
        .iter()
        .map(|&b| if b == b'\r' || b == b'\n' { b' ' } else { b })
        .collect();
    let mut header = Vec::with_capacity(value.len() + 16);
    header.extend_from_slice(b"Subject: ");
    header.extend_from_slice(&value);
    header.extend_from_slice(b"\r\n\r\n");
    mail_parser::MessageParser::default()
        .parse(&header)
        .and_then(|m| m.subject().map(str::to_owned))
        .unwrap_or_else(|| String::from_utf8_lossy(&value).trim().to_string())
}

/// Quotes a string for an IMAP command argument.
pub fn quote(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ");
    format!("\"{escaped}\"")
}

fn role_of(name: &str, attributes: &[NameAttribute<'_>]) -> Option<SpecialRole> {
    if name.eq_ignore_ascii_case("INBOX") {
        return Some(SpecialRole::Inbox);
    }
    attributes.iter().find_map(|a| match a {
        NameAttribute::Sent => Some(SpecialRole::Sent),
        NameAttribute::Drafts => Some(SpecialRole::Drafts),
        NameAttribute::Trash => Some(SpecialRole::Trash),
        NameAttribute::Junk => Some(SpecialRole::Junk),
        NameAttribute::Archive => Some(SpecialRole::Archive),
        NameAttribute::All => Some(SpecialRole::All),
        NameAttribute::Flagged => Some(SpecialRole::Flagged),
        _ => None,
    })
}

/// Lowercases, strips Latin accents and collapses whitespace so folder names
/// compare equal across spellings ("Éléments supprimés" == "elements supprimes").
pub fn fold_name(value: &str) -> String {
    let folded: String = value
        .trim()
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Common folder names per role (en, es, pt, it, fr, de, nl and provider
/// variants). Compared through [`fold_name`], so accents and case do not matter.
const NAME_ROLES: &[(SpecialRole, &[&str])] = &[
    (
        SpecialRole::Trash,
        &[
            "Trash",
            "Deleted Items",
            "Deleted Messages",
            "Bin",
            "Papelera",
            "Elementos eliminados",
            "Lixeira",
            "Lixo",
            "Itens excluídos",
            "Cestino",
            "Posta eliminata",
            "Corbeille",
            "Éléments supprimés",
            "Papierkorb",
            "Gelöschte Elemente",
            "Prullenbak",
            "Verwijderde items",
        ],
    ),
    (
        SpecialRole::Junk,
        &[
            "Junk",
            "Junk E-mail",
            "Junk Email",
            "Spam",
            "Bulk Mail",
            "Correo no deseado",
            "Lixo eletrônico",
            "Posta indesiderata",
            "Courrier indésirable",
            "Indésirables",
            "Junk-E-Mail",
            "Ongewenste e-mail",
        ],
    ),
    (
        SpecialRole::Drafts,
        &[
            "Drafts",
            "Draft",
            "Borradores",
            "Rascunhos",
            "Bozze",
            "Brouillons",
            "Entwürfe",
            "Concepten",
        ],
    ),
    (
        SpecialRole::Sent,
        &[
            "Sent",
            "Sent Items",
            "Sent Mail",
            "Sent Messages",
            "Enviados",
            "Elementos enviados",
            "Itens enviados",
            "Posta inviata",
            "Inviati",
            "Éléments envoyés",
            "Envoyés",
            "Gesendete Elemente",
            "Gesendet",
            "Verzonden items",
        ],
    ),
    (
        SpecialRole::Archive,
        &[
            "Archive", "Archives", "Archivo", "Arquivo", "Archivio", "Archiv", "Archief",
        ],
    ),
];

/// Strips a leading `prefix` + the server's advertised delimiter
/// (case-insensitive prefix) from `path`. Without a delimiter nothing is
/// stripped: "INBOX.Trash" is then just a flat name, never a Trash folder.
fn strip_container<'a>(path: &'a str, prefix: &str, delimiter: Option<&str>) -> Option<&'a str> {
    let delimiter = delimiter.filter(|d| !d.is_empty())?;
    let head = path.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    path[prefix.len()..].strip_prefix(delimiter)
}

/// The role a folder's *name* suggests, for servers that give no SPECIAL-USE
/// flag. Only a top-level folder, one directly under `INBOX` (joined with the server's advertised delimiter) or
/// one inside `[Gmail]`/`[Google Mail]` qualifies: "Projects/Sent" never does.
pub fn name_role(path: &str, delimiter: Option<&str>) -> Option<SpecialRole> {
    let rest = ["INBOX", "[Gmail]", "[Google Mail]"]
        .iter()
        .find_map(|prefix| strip_container(path, prefix, delimiter))
        .unwrap_or(path);
    if rest.is_empty() || delimiter.is_some_and(|d| !d.is_empty() && rest.contains(d)) {
        return None;
    }
    let wanted = fold_name(rest);
    NAME_ROLES
        .iter()
        .find(|(_, names)| names.iter().any(|n| fold_name(n) == wanted))
        .map(|(role, _)| *role)
}

/// Gives name-recognised roles to folders the server left without one. A role
/// the server already assigned (SPECIAL-USE) is never overridden or duplicated;
/// when several names match one role the shallowest, then shortest, path wins.
pub fn assign_name_roles(folders: &mut [Folder]) {
    for (role, _) in NAME_ROLES {
        if folders.iter().any(|f| f.role == Some(*role)) {
            continue;
        }
        let best = folders
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.role.is_none()
                    && f.selectable
                    && name_role(&f.path, f.delimiter.as_deref()) == Some(*role)
            })
            .min_by_key(|(_, f)| {
                let depth = f
                    .delimiter
                    .as_deref()
                    .filter(|d| !d.is_empty())
                    .map_or(0, |d| f.path.matches(d).count());
                (depth, f.path.len(), f.path.clone())
            })
            .map(|(i, _)| i);
        if let Some(i) = best {
            folders[i].role = Some(*role);
        }
    }
}

/// Applies the user's manual mapping on top of the detected roles: manual >
/// SPECIAL-USE > name table. A mapped role is taken away from whatever folder
/// had it and given to the chosen one. A mapping that points at a folder that
/// no longer exists, is not selectable or is the INBOX is ignored (automatic).
pub fn apply_special_folders(folders: &mut [Folder], mapping: &SpecialFolders) {
    // Fail closed: a path the mapping gives to two or more roles serves none of
    // them, and those roles resolve as unknown (the user is asked) rather than
    // letting the last one win.
    let conflicted = mapping.conflicts();
    for (role, _) in &conflicted {
        for f in folders.iter_mut() {
            if f.role == Some(*role) {
                f.role = None;
            }
        }
    }
    // The contested path itself serves no role at all, neither the manual
    // ones nor one the server flagged or its name suggests.
    for (_, path) in &conflicted {
        for f in folders
            .iter_mut()
            .filter(|f| same_mailbox(&f.path, path) && f.role != Some(SpecialRole::Inbox))
        {
            f.role = None;
        }
    }
    for role in SpecialRole::MAPPABLE {
        if conflicted.iter().any(|(r, _)| *r == role) {
            continue;
        }
        let Some(path) = mapping.get(role) else {
            continue;
        };
        let Some(target) = folders
            .iter()
            .position(|f| f.path == path && f.selectable && f.role != Some(SpecialRole::Inbox))
        else {
            continue;
        };
        for f in folders.iter_mut() {
            if f.role == Some(role) {
                f.role = None;
            }
        }
        folders[target].role = Some(role);
    }
}

/// Refuses a source folder whose path the manual mapping gives to two or more
/// roles: its role is unresolved, so no message action may touch it until the
/// user fixes Carpetas especiales. Called before any SELECT or mutation.
pub fn ensure_source_not_contested(mapping: &SpecialFolders, folder: &str) -> AppResult<()> {
    if mapping
        .conflicts()
        .iter()
        .any(|(_, path)| same_mailbox(path, folder))
    {
        return Err(AppError::rejected(
            invalid::SPECIAL_FOLDER_CONTESTED,
            format!(
                "“{folder}” is assigned to more than one special role; fix Carpetas especiales first"
            ),
        ));
    }
    Ok(())
}

/// What deleting messages of `folder` does.
#[derive(Debug, PartialEq, Eq)]
pub enum DeletePlan {
    /// Move to the Trash folder at this path.
    MoveTo(String),
    /// The messages already are in Trash: delete them for good.
    ExpungeInPlace,
}

/// THE role lookup: the selectable folder that resolved to `role` (the list
/// comes from [`list_folders_mapped`], so manual mapping, SPECIAL-USE and names
/// are already applied). Every action that needs a special folder asks here.
pub fn by_role(folders: &[Folder], role: SpecialRole) -> Option<&Folder> {
    folders
        .iter()
        .find(|f| f.role == Some(role) && f.selectable)
}

/// [`by_role`], or the error that makes the interface ask the user for the folder.
pub fn require_role(folders: &[Folder], role: SpecialRole) -> AppResult<&Folder> {
    by_role(folders, role).ok_or(AppError::SpecialFolderMissing(role))
}

/// Whether `path` resolved to the Junk role among `folders`.
pub fn is_junk(folders: &[Folder], path: &str) -> bool {
    role_at(folders, path) == Some(SpecialRole::Junk)
}

/// The role `path` resolved to, when it has one.
pub fn role_at(folders: &[Folder], path: &str) -> Option<SpecialRole> {
    folders.iter().find(|f| f.path == path).and_then(|f| f.role)
}

/// Decides where deleted mail goes. Without a known Trash nothing may happen:
/// the caller gets [`AppError::SpecialFolderMissing`] and asks the user.
pub fn delete_plan(folders: &[Folder], folder: &str) -> AppResult<DeletePlan> {
    let trash = require_role(folders, SpecialRole::Trash)?;
    if trash.path == folder {
        Ok(DeletePlan::ExpungeInPlace)
    } else {
        Ok(DeletePlan::MoveTo(trash.path.clone()))
    }
}

/// The new full path for moving `folder` under `parent` (`None` = account root),
/// keeping its own name and using the server's hierarchy delimiter.
pub fn move_target(
    folder: &str,
    parent: Option<&str>,
    delimiter: Option<&str>,
) -> AppResult<String> {
    let leaf = match delimiter.filter(|d| !d.is_empty()) {
        Some(d) => folder.rsplit(d).next().unwrap_or(folder),
        None => folder,
    };
    if leaf.trim().is_empty() {
        return Err(AppError::rejected(
            invalid::FOLDER_INVALID,
            "Invalid folder path",
        ));
    }
    let Some(parent) = parent.filter(|p| !p.is_empty()) else {
        return Ok(leaf.to_owned());
    };
    let d = delimiter.filter(|d| !d.is_empty()).ok_or_else(|| {
        AppError::rejected(
            invalid::FOLDER_SERVER,
            "This server has no folder hierarchy",
        )
    })?;
    if parent == folder
        || parent
            .strip_prefix(folder)
            .is_some_and(|r| r.starts_with(d))
    {
        return Err(AppError::rejected(
            invalid::FOLDER_INTO_ITSELF,
            "A folder cannot be moved into itself",
        ));
    }
    Ok(format!("{parent}{d}{leaf}"))
}

/// Only Trash and Junk may be emptied.
pub fn can_empty(role: Option<SpecialRole>) -> bool {
    matches!(role, Some(SpecialRole::Trash | SpecialRole::Junk))
}

/// Compresses UIDs into IMAP ranges ("1:3,7,9:10").
pub fn uid_ranges(uids: &[u32]) -> String {
    let mut sorted = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}:{end}")
        });
        i += 1;
    }
    parts.join(",")
}

/// Moves a folder under another parent (or the root) with one RENAME.
pub async fn move_folder(
    session: &mut ImapSession,
    folder: &str,
    parent: Option<&str>,
    mapping: &SpecialFolders,
) -> AppResult<()> {
    let folders = list_folders_mapped(session, mapping).await?;
    let delimiter = folders
        .iter()
        .find(|f| f.path == folder)
        .and_then(|f| f.delimiter.clone());
    let target = move_target(folder, parent, delimiter.as_deref())?;
    if target == folder {
        return Ok(());
    }
    mutate_folder(
        session,
        crate::folder_management::Mutation::Rename(folder, &target),
        mapping,
    )
    .await
}

/// The message count, UIDVALIDITY and highest UID of a folder, read without
/// changing it (EXAMINE). The "empty folder" confirmation captures these and
/// [`empty_folder`] only ever touches that generation and those UIDs.
pub async fn folder_snapshot<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
) -> AppResult<FolderSnapshot> {
    let mailbox = session.examine(folder).await?;
    let uid_validity = mailbox.uid_validity.ok_or_else(|| {
        AppError::Imap("The server did not report UIDVALIDITY for this folder".into())
    })?;
    // Anything that arrives later gets a UID of at least UIDNEXT, above this bound.
    let max_uid = match mailbox.uid_next {
        Some(next) => next.saturating_sub(1),
        None => highest_uid(session).await?,
    };
    Ok(FolderSnapshot {
        count: mailbox.exists,
        uid_validity,
        max_uid,
    })
}

/// Permanently deletes the messages of the *currently resolved* Trash or Junk
/// folder (manual mapping > SPECIAL-USE > names) that the user confirmed:
/// those with UID `1..=max_uid` of the confirmed generation. Returns how many.
/// The folder is selected through [`select_bound`], so another generation is
/// refused before a single flag is set, and mail that arrived after the
/// confirmation (a higher UID) is never touched. Needs UIDPLUS: a mailbox-wide
/// EXPUNGE could not honour that bound.
pub async fn empty_folder<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    max_uid: u32,
    mapping: &SpecialFolders,
) -> AppResult<u32> {
    ensure_source_not_contested(mapping, &folder.folder)?;
    let folders = list_folders_mapped(session, mapping).await?;
    if !can_empty(role_at(&folders, &folder.folder)) {
        return Err(AppError::rejected(
            invalid::FOLDER_NOT_EMPTYABLE,
            "Only Trash and Junk folders can be emptied",
        ));
    }
    let bound = bind_for_removal(session, folder).await?;
    if max_uid == 0 {
        return Ok(0);
    }
    let uids: Vec<u32> = session
        .uid_search(format!("UID 1:{max_uid}"))
        .await?
        .into_iter()
        .collect();
    if uids.is_empty() {
        return Ok(0);
    }
    expunge_exact(session, &bound, &uids)
        .await
        .map_err(AppError::from)?;
    Ok(uids.len() as u32)
}

/// Marks every unread message of a folder as read; returns how many. The
/// folder is named, not bound to a generation: UNSEEN is searched and stored
/// in one selection, so only messages that are unread right now are touched.
pub async fn mark_folder_read<S: Stream>(session: &mut Session<S>, folder: &str) -> AppResult<u32> {
    session.select(folder).await?;
    let uids: Vec<u32> = session.uid_search("UNSEEN").await?.into_iter().collect();
    for chunk in uids.chunks(500) {
        let set = uid_ranges(chunk);
        session
            .run_command_and_check_ok(format!("UID STORE {set} +FLAGS.SILENT (\\Seen)"))
            .await?;
    }
    Ok(uids.len() as u32)
}

/// Validates a fresh server LIST, with roles resolved exactly as the interface
/// sees them (manual mapping > SPECIAL-USE > names), before sending exactly
/// one mutation. Every special folder, and any folder containing one, is protected.
pub async fn mutate_folder<S: Stream>(
    session: &mut Session<S>,
    mutation: crate::folder_management::Mutation<'_>,
    mapping: &SpecialFolders,
) -> AppResult<()> {
    use crate::folder_management::{self, Mailbox, Mutation};

    let destructive = !matches!(mutation, Mutation::Create(_));
    if destructive && !session.capabilities().await?.has_str("SPECIAL-USE") {
        return Err(AppError::Unsupported(Capability::SpecialUse));
    }
    let (folders, flagged) = list_roles(session, mapping, destructive).await?;
    let mailboxes: Vec<Mailbox> = folders
        .iter()
        .zip(flagged)
        .map(|(f, flagged)| Mailbox {
            path: f.path.clone(),
            delimiter: f.delimiter.clone(),
            protected: flagged
                || f.role.is_some()
                || SpecialRole::MAPPABLE
                    .iter()
                    .any(|r| mapping.get(*r) == Some(f.path.as_str())),
        })
        .collect();
    let command = folder_management::prepare(&mailboxes, mutation)?;
    session.run_command_and_check_ok(command).await?;
    Ok(())
}

/// One LIST, reading the tagged completion ourselves (async-imap's LIST stream
/// discards its status, so it cannot tell an accepted request from NO/BAD).
/// With `special_use` the server is asked for the SPECIAL-USE attributes
/// explicitly (RFC 6154). The flag is true for folders carrying any server attribute
/// beyond the plain hierarchy ones.
async fn list_raw<S: Stream>(
    session: &mut Session<S>,
    special_use: bool,
) -> AppResult<Vec<(Folder, bool)>> {
    let request = session
        .run_command(if special_use {
            "LIST \"\" * RETURN (SPECIAL-USE)"
        } else {
            "LIST \"\" *"
        })
        .await?;
    let mut listed = Vec::new();
    loop {
        let response = session
            .read_response()
            .await?
            .ok_or_else(AppError::closed)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::List(row)) => {
                let flagged = row.name_attributes.iter().any(|attribute| match attribute {
                    NameAttribute::NoSelect
                    | NameAttribute::NoInferiors
                    | NameAttribute::Marked
                    | NameAttribute::Unmarked => false,
                    NameAttribute::Extension(value)
                        if value.eq_ignore_ascii_case("\\HasChildren")
                            || value.eq_ignore_ascii_case("\\HasNoChildren") =>
                    {
                        false
                    }
                    _ => true,
                });
                let path = row.name.to_string();
                let delimiter = row.delimiter.as_deref().map(str::to_owned);
                let name = match &delimiter {
                    Some(d) if !d.is_empty() => {
                        path.rsplit(d.as_str()).next().unwrap_or(&path).to_string()
                    }
                    _ => path.clone(),
                };
                listed.push((
                    Folder {
                        role: role_of(&path, &row.name_attributes),
                        selectable: !row
                            .name_attributes
                            .iter()
                            .any(|a| matches!(a, NameAttribute::NoSelect)),
                        name,
                        path,
                        delimiter,
                    },
                    flagged,
                ));
            }
            Response::Done { tag, status, .. } if tag == &request => {
                if *status != Status::Ok {
                    return Err(AppError::Imap(
                        "Server refused folder metadata request".into(),
                    ));
                }
                break;
            }
            Response::Data {
                status: Status::Bye,
                ..
            } => return Err(AppError::closed()),
            _ => {}
        }
    }
    Ok(listed)
}

/// The single role resolver: server order kept; roles = manual mapping >
/// SPECIAL-USE > names. The second list says which folders carry server attributes.
async fn list_roles<S: Stream>(
    session: &mut Session<S>,
    mapping: &SpecialFolders,
    special_use: bool,
) -> AppResult<(Vec<Folder>, Vec<bool>)> {
    let (mut folders, flagged): (Vec<Folder>, Vec<bool>) =
        list_raw(session, special_use).await?.into_iter().unzip();
    assign_name_roles(&mut folders);
    apply_special_folders(&mut folders, mapping);
    Ok((folders, flagged))
}

/// Folders with automatic roles only (no manual mapping).
pub async fn list_folders<S: Stream>(session: &mut Session<S>) -> AppResult<Vec<Folder>> {
    list_folders_mapped(session, &SpecialFolders::default()).await
}

/// Folders with roles resolved as: manual mapping > SPECIAL-USE > name table.
/// SPECIAL-USE attributes are requested explicitly when the server advertises
/// SPECIAL-USE or LIST-EXTENDED, so a real \Trash beats a name guess.
pub async fn list_folders_mapped<S: Stream>(
    session: &mut Session<S>,
    mapping: &SpecialFolders,
) -> AppResult<Vec<Folder>> {
    let caps = session.capabilities().await?;
    let special_use = caps.has_str("SPECIAL-USE") || caps.has_str("LIST-EXTENDED");
    let (mut folders, _) = match list_roles(session, mapping, special_use).await {
        Err(AppError::Imap(_)) if special_use => list_roles(session, mapping, false).await?,
        other => other?,
    };
    folders.sort_by_key(|f| {
        (
            f.role != Some(SpecialRole::Inbox),
            f.role.is_none(),
            f.path.to_lowercase(),
        )
    });
    Ok(folders)
}

fn addresses(list: Option<&Vec<async_imap::imap_proto::Address<'_>>>) -> Vec<Address> {
    list.map(|items| {
        items
            .iter()
            .filter_map(|a| {
                let mailbox = a
                    .mailbox
                    .as_deref()
                    .map(|m| String::from_utf8_lossy(m).into_owned())?;
                let email = match a.host.as_deref() {
                    Some(host) => format!("{}@{}", mailbox, String::from_utf8_lossy(host)),
                    None => mailbox,
                };
                let name = a
                    .name
                    .as_deref()
                    .map(decode_header_value)
                    .filter(|n| !n.trim().is_empty());
                Some(Address { name, email })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// How a listing judges its senders: the account's authserv-id (`None` until
/// learned: then nobody is verified) and its special-folder mapping, which
/// tells whether the listed folder is Junk.
#[derive(Debug, Clone, Default)]
pub struct Judge {
    pub authserv: Option<String>,
    pub mapping: SpecialFolders,
    /// The account's folders as last listed; with them a listing tells Junk
    /// without asking the server. `None`: the listing looks them up.
    pub folders: Option<std::sync::Arc<Vec<Folder>>>,
}

impl Judge {
    pub fn of(account: &Account, folders: Option<std::sync::Arc<Vec<Folder>>>) -> Self {
        Self {
            authserv: account.authserv_id.clone(),
            mapping: account.special_folders.clone(),
            folders,
        }
    }
}

/// What one listing needs to settle `sender_verified`, resolved once: the
/// authserv-id in force, whether the folder is Junk, and the id the listing
/// itself learned (see [`Verdict::learn`]).
struct Verdict {
    authserv: Option<String>,
    in_junk: bool,
    learned: Option<String>,
}

impl Verdict {
    /// For `folder`: its role comes from the folders the account holds, or
    /// from the server when it holds none yet (the INBOX never needs a lookup).
    async fn resolve<S: Stream>(
        session: &mut Session<S>,
        folder: &str,
        judge: &Judge,
    ) -> AppResult<Self> {
        match &judge.folders {
            Some(folders) => Ok(Self::within(judge, folders, folder)),
            None => {
                let in_junk = is_junk_folder(session, folder, &judge.mapping).await?;
                Ok(Self::new(judge, in_junk))
            }
        }
    }

    /// For `folder` out of folders already listed (no further lookup).
    fn within(judge: &Judge, folders: &[Folder], folder: &str) -> Self {
        Self::new(judge, is_junk(folders, folder))
    }

    fn new(judge: &Judge, in_junk: bool) -> Self {
        Self {
            authserv: judge.authserv.clone(),
            in_junk,
            learned: None,
        }
    }

    /// While the account's authserv-id is unknown, adopts the one this
    /// listing's own headers agree on (`trusted::learn_authserv`), so the very
    /// page that taught it is judged with it.
    fn learn(&mut self, fetches: &[Fetch]) {
        let headers: Vec<&[u8]> = fetches.iter().filter_map(Fetch::header).collect();
        self.learn_from(&headers);
    }

    /// [`Verdict::learn`] on the header blocks of one listing.
    fn learn_from(&mut self, headers: &[&[u8]]) {
        if self.authserv.is_some() {
            return;
        }
        let samples: Vec<(String, String)> = headers
            .iter()
            .filter_map(|raw| crate::trusted::authserv_sample(raw))
            .collect();
        self.learned = crate::trusted::learn_authserv(&samples);
        self.authserv = self.learned.clone();
    }

    /// The one sender verdict (`SenderCheck`), applied to a header block.
    fn verified(&self, headers: &[u8]) -> bool {
        crate::trusted::SenderCheck::from_headers(headers, self.in_junk, self.authserv.as_deref())
            .verified()
    }

    /// The summaries of FETCH responses, each judged by the one verdict function.
    fn summaries(&self, fetches: &[Fetch]) -> Vec<MessageSummary> {
        fetches.iter().filter_map(|f| self.summary(f)).collect()
    }

    fn summary(&self, fetch: &Fetch) -> Option<MessageSummary> {
        summary(fetch, self.verified(fetch.header().unwrap_or_default()))
    }
}

fn summary(fetch: &Fetch, sender_verified: bool) -> Option<MessageSummary> {
    let uid = fetch.uid?;
    let envelope = fetch.envelope();
    let flags: Vec<Flag<'_>> = fetch.flags().collect();
    Some(MessageSummary {
        uid,
        subject: envelope
            .and_then(|e| e.subject.as_deref())
            .map(decode_header_value)
            .unwrap_or_default(),
        from: addresses(envelope.and_then(|e| e.from.as_ref())),
        to: addresses(envelope.and_then(|e| e.to.as_ref())),
        date: fetch.internal_date().map(|d| d.to_rfc3339()),
        seen: flags.contains(&Flag::Seen),
        flagged: flags.contains(&Flag::Flagged),
        answered: flags.contains(&Flag::Answered),
        size: fetch.size.unwrap_or(0),
        preview: None,
        sender_verified,
    })
}

/// Distinct-section FETCH commands allowed per round (hard cap), so a page
/// never costs an unbounded number of round trips. Sections are processed in
/// order, so one round covers up to 32 distinct sections, far more than a page
/// of real mail has; any beyond that stay unknown (`None`) and are retried.
const MAX_PREVIEW_GROUPS: usize = 32;

fn part_node(bs: &async_imap::imap_proto::BodyStructure<'_>) -> crate::preview::PartNode {
    use crate::preview::PartNode;
    use async_imap::imap_proto::{
        BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentEncoding,
    };
    fn leaf(common: &BodyContentCommon<'_>, other: &BodyContentSinglePart<'_>) -> PartNode {
        let charset = common
            .ty
            .params
            .as_ref()
            .and_then(|p| p.iter().find(|(k, _)| k.eq_ignore_ascii_case("charset")))
            .map(|(_, v)| v.to_string());
        let encoding = match &other.transfer_encoding {
            ContentEncoding::SevenBit => "7bit".to_string(),
            ContentEncoding::EightBit => "8bit".to_string(),
            ContentEncoding::Binary => "binary".to_string(),
            ContentEncoding::Base64 => "base64".to_string(),
            ContentEncoding::QuotedPrintable => "quoted-printable".to_string(),
            ContentEncoding::Other(o) => o.to_ascii_lowercase(),
        };
        PartNode::Leaf {
            ty: common.ty.ty.to_string(),
            subtype: common.ty.subtype.to_string(),
            charset,
            encoding,
            octets: other.octets,
            attachment: common
                .disposition
                .as_ref()
                .is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment")),
        }
    }
    match bs {
        BodyStructure::Multipart { common, bodies, .. } => PartNode::Multipart {
            subtype: common.ty.subtype.to_string(),
            attachment: common
                .disposition
                .as_ref()
                .is_some_and(|d| d.ty.eq_ignore_ascii_case("attachment")),
            children: bodies.iter().map(part_node).collect(),
        },
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => leaf(common, other),
    }
}

/// Fetches `BODY.PEEK[section]<0.limit>` for each `(uid, candidate)`, one
/// FETCH per distinct section (messages sharing a section are batched).
/// Returns the slice read for every UID the server answered.
async fn fetch_part_slices<S: Stream>(
    session: &mut Session<S>,
    wanted: &[(u32, &crate::preview::Candidate)],
    limit: u32,
) -> AppResult<std::collections::HashMap<u32, Vec<u8>>> {
    use async_imap::imap_proto::SectionPath;
    let mut groups: std::collections::BTreeMap<String, Vec<u32>> =
        std::collections::BTreeMap::new();
    for (uid, c) in wanted {
        groups.entry(c.section_string()).or_default().push(*uid);
    }
    let mut out = std::collections::HashMap::new();
    for (section, uids) in groups.into_iter().take(MAX_PREVIEW_GROUPS) {
        let set = uid_set(&uids)?;
        let path = SectionPath::Part(
            section.split('.').filter_map(|n| n.parse().ok()).collect(),
            None,
        );
        let query = format!("(UID BODY.PEEK[{section}]<0.{limit}>)");
        // A refused FETCH leaves this section unknown; a broken connection is an error.
        let Some(fetches) = unless_refused(uid_fetch_all(session, &set, &query).await)? else {
            continue;
        };
        for fetch in &fetches {
            if let Some(uid) = fetch.uid {
                out.insert(uid, fetch.section(&path).unwrap_or_default().to_vec());
            }
        }
    }
    Ok(out)
}

/// A server refusal (NO/BAD, the connection is fine) as `None`; every other
/// error, a broken connection above all, still fails the caller so the dead
/// session is dropped instead of being reused.
fn unless_refused<T>(result: AppResult<T>) -> AppResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(AppError::Imap(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

/// Fills in `preview` for each message. One batched `FETCH BODYSTRUCTURE`
/// picks the best text part of every message (text/plain, else text/html;
/// never attachments or encrypted mail); then a bounded slice of exactly that
/// part is fetched per distinct section, decoded and cleaned to text. A
/// message with nothing safe to show gets `Some("")` (so the index does not
/// ask again); a message the server did not answer for keeps `None`.
/// `BODY.PEEK` never sets \Seen and nothing is stored but the snippet. A server
/// refusal leaves the previews unknown; a broken connection is an error.
async fn attach_previews<S: Stream>(
    session: &mut Session<S>,
    messages: &mut [MessageSummary],
) -> AppResult<()> {
    use crate::preview::{Candidate, PART_SLICE_BYTES, PART_SLICE_RETRY_BYTES, preview_from_slice};
    if messages.is_empty() {
        return Ok(());
    }
    let uids: Vec<u32> = messages.iter().map(|m| m.uid).collect();
    let set = uid_set(&uids)?;
    let Some(fetches) = unless_refused(uid_fetch_all(session, &set, "(UID BODYSTRUCTURE)").await)?
    else {
        return Ok(());
    };
    let mut plan: std::collections::HashMap<u32, Vec<Candidate>> = std::collections::HashMap::new();
    for fetch in &fetches {
        if let (Some(uid), Some(bs)) = (fetch.uid, fetch.bodystructure()) {
            plan.insert(uid, crate::preview::candidates(&part_node(bs)));
        }
    }

    // Messages with no safe text part are settled now; the others once a slice answers.
    let mut result: std::collections::HashMap<u32, String> = plan
        .iter()
        .filter(|(_, c)| c.is_empty())
        .map(|(uid, _)| (*uid, String::new()))
        .collect();
    for rank in 0..2usize {
        let mut limit = PART_SLICE_BYTES;
        let mut pending: Vec<u32> = plan
            .iter()
            .filter(|(uid, c)| c.len() > rank && result.get(*uid).is_none_or(String::is_empty))
            .map(|(uid, _)| *uid)
            .collect();
        loop {
            if pending.is_empty() {
                break;
            }
            let wanted: Vec<(u32, &Candidate)> =
                pending.iter().map(|uid| (*uid, &plan[uid][rank])).collect();
            let slices = fetch_part_slices(session, &wanted, limit).await?;
            let mut retry = Vec::new();
            for (uid, candidate) in &wanted {
                let Some(data) = slices.get(uid) else {
                    // Not answered: stays unknown unless an earlier part already decided.
                    continue;
                };
                let truncated = data.len() as u32 >= limit;
                let text = preview_from_slice(candidate, data, truncated);
                if !text.is_empty() {
                    result.insert(*uid, text);
                } else {
                    result.entry(*uid).or_default();
                    if truncated && limit < PART_SLICE_RETRY_BYTES && candidate.html {
                        retry.push(*uid);
                    }
                }
            }
            if retry.is_empty() || limit >= PART_SLICE_RETRY_BYTES {
                break;
            }
            limit = PART_SLICE_RETRY_BYTES;
            pending = retry;
        }
    }
    for m in messages {
        m.preview = result.remove(&m.uid);
    }
    Ok(())
}

/// What a listing FETCHes per message. The two header fields feed the sender
/// verdict (`From` and `Authentication-Results`); `BODY.PEEK` never sets \Seen.
const SUMMARY_ITEMS: &str = "(UID FLAGS ENVELOPE INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM AUTHENTICATION-RESULTS)])";

/// Newest-first messages `skip..skip + count` read from the server. Previews
/// already in the index (`known`) are reused; only the others are fetched. The
/// page is also what the account's authserv-id is learned from.
async fn fetch_slice(
    session: &mut ImapSession,
    exists: u32,
    skip: u32,
    count: u32,
    known: &std::collections::HashMap<u32, String>,
    verdict: &mut Verdict,
) -> AppResult<Vec<MessageSummary>> {
    let Some(seq) = offset_sequence(exists, skip, count) else {
        return Ok(Vec::new());
    };
    let fetches: Vec<Fetch> = session
        .fetch(seq, SUMMARY_ITEMS)
        .await?
        .try_collect()
        .await?;
    verdict.learn(&fetches);
    let (mut have, mut missing): (Vec<MessageSummary>, Vec<MessageSummary>) = verdict
        .summaries(&fetches)
        .into_iter()
        .partition(|m| known.contains_key(&m.uid));
    for m in &mut have {
        m.preview = known.get(&m.uid).cloned();
    }
    attach_previews(session, &mut missing).await?;
    have.extend(missing);
    have.sort_by_key(|a| std::cmp::Reverse(a.uid));
    Ok(have)
}

/// Refuses a request made against another generation of the folder: UIDs are
/// only meaningful with the UIDVALIDITY they were listed under. The error is
/// the typed [`AppError::StaleFolder`], never a message the interface parses.
pub fn validity_matches(expected: u32, actual: Option<u32>) -> AppResult<()> {
    if actual == Some(expected) {
        Ok(())
    } else {
        Err(AppError::StaleFolder)
    }
}

/// THE guard of the message-identity contract (see `message_ref.rs`): opens
/// `folder` (SELECT when `writable`, EXAMINE otherwise) and refuses with
/// [`AppError::StaleFolder`] unless the server's UIDVALIDITY is the one the
/// ref carries. Every command that fetches, flags, copies, moves or expunges
/// UIDs calls this first; nothing else in the backend selects a folder to act
/// on UIDs it received from the interface.
pub async fn select_bound<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    writable: bool,
) -> AppResult<Bound> {
    bind(session, folder, writable, false).await
}

/// Proof that a folder is selected at the generation a [`FolderRef`] names, and
/// of what the server was already asked about it. Later steps of the same
/// operation take `&Bound` instead of selecting or checking capabilities again.
#[derive(Debug)]
pub struct Bound {
    /// The SELECT/EXAMINE response.
    pub mailbox: Mailbox,
    /// The server advertised UIDPLUS (checked by this operation, not assumed).
    uidplus: bool,
}

async fn bind<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    writable: bool,
    uidplus: bool,
) -> AppResult<Bound> {
    let mailbox = if writable {
        session.select(&folder.folder).await?
    } else {
        session.examine(&folder.folder).await?
    };
    validity_matches(folder.uid_validity, mailbox.uid_validity)?;
    Ok(Bound { mailbox, uidplus })
}

/// The binding for removing messages by UID: UIDPLUS is checked first (a server
/// without it is refused before anything is selected, because a plain EXPUNGE
/// would also remove what something else marked \Deleted), then the folder is
/// selected through the generation check. One CAPABILITY and one SELECT.
pub async fn bind_for_removal<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
) -> AppResult<Bound> {
    require_uidplus(session).await?;
    bind(session, folder, true, true).await
}

async fn uid_fetch_all<S: Stream>(
    session: &mut Session<S>,
    set: &str,
    query: &str,
) -> AppResult<Vec<Fetch>> {
    let fetches: Vec<Fetch> = session.uid_fetch(set, query).await?.try_collect().await?;
    Ok(fetches)
}

/// Flags of the cached UID range `lo:hi`, and the highest mod-sequence seen.
/// With CONDSTORE and a known mod-sequence only the changes since then come
/// back (CHANGEDSINCE); otherwise every flag in the range is read.
async fn fetch_flag_updates(
    session: &mut ImapSession,
    lo: u32,
    hi: u32,
    prior_modseq: Option<u64>,
) -> AppResult<(Vec<FlagUpdate>, Option<u64>)> {
    let set = format!("{lo}:{hi}");
    let condstore = session.capabilities().await?.has_str("CONDSTORE");
    let fetches = if condstore {
        let query = match prior_modseq {
            Some(modseq) => format!("(UID FLAGS) (CHANGEDSINCE {modseq})"),
            None => "(UID FLAGS MODSEQ)".to_string(),
        };
        match uid_fetch_all(session, &set, &query).await {
            Ok(fetches) => fetches,
            Err(e @ AppError::Network(_)) => return Err(e),
            // The folder may not keep mod-sequences: read every flag instead.
            Err(_) => uid_fetch_all(session, &set, "(UID FLAGS)").await?,
        }
    } else {
        uid_fetch_all(session, &set, "(UID FLAGS)").await?
    };
    let mut modseq: Option<u64> = None;
    let mut updates = Vec::new();
    for fetch in &fetches {
        let Some(uid) = fetch.uid else { continue };
        modseq = modseq.max(fetch.modseq);
        let flags: Vec<Flag<'_>> = fetch.flags().collect();
        updates.push(FlagUpdate {
            uid,
            seen: flags.contains(&Flag::Seen),
            flagged: flags.contains(&Flag::Flagged),
            answered: flags.contains(&Flag::Answered),
        });
    }
    Ok((updates, modseq))
}

/// A new, empty index for a folder generation.
fn empty_index(uid_validity: u32, mailbox: &Mailbox) -> FolderIndex {
    let mut index = FolderIndex::new(uid_validity);
    index.highest_modseq = mailbox.highest_modseq;
    index
}

/// Brings a cached folder index up to date on the selected folder: fetches
/// only UIDs above the highest cached one, refreshes the flags of the cached
/// range, and drops UIDs the server no longer has.
async fn sync_index(
    session: &mut ImapSession,
    mailbox: &Mailbox,
    mut index: FolderIndex,
    cap: usize,
    verdict: &Verdict,
) -> AppResult<FolderIndex> {
    let mut delta = Delta::default();

    let nothing_new = mailbox
        .uid_next
        .is_some_and(|next| next <= index.highest_uid.saturating_add(1));
    if !nothing_new && mailbox.exists > 0 {
        // Find the new UIDs first (cheap), then read envelopes of only the newest few.
        let found = session
            .uid_search(format!("UID {}:*", index.highest_uid.saturating_add(1)))
            .await?;
        let (newest, overflow) = newest_new_uids(found, index.highest_uid, MAX_NEW_FETCH);
        if overflow {
            // So much arrived that the cached rows no longer reach the newest ones:
            // start over from the newest; older rows load on demand through paging.
            index.messages.clear();
            index.highest_modseq = mailbox.highest_modseq;
        }
        if !newest.is_empty() {
            let set = newest
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let fetches = uid_fetch_all(session, &set, SUMMARY_ITEMS).await?;
            let mut fresh = verdict.summaries(&fetches);
            fresh.sort_by_key(|a| std::cmp::Reverse(a.uid));
            attach_previews(session, &mut fresh).await?;
            delta.fresh = fresh;
        }
    }

    let range = match (index.messages.first(), index.messages.last()) {
        (Some(newest), Some(oldest)) => Some((oldest.uid, newest.uid)),
        _ => None,
    };
    if let Some((lo, hi)) = range {
        let unchanged =
            mailbox.highest_modseq.is_some() && mailbox.highest_modseq == index.highest_modseq;
        if !unchanged {
            let (flags, seen_modseq) =
                fetch_flag_updates(session, lo, hi, index.highest_modseq).await?;
            delta.flags = flags;
            // The EXAMINE value predates the fetch, so a concurrent change is seen again next time.
            delta.highest_modseq = mailbox
                .highest_modseq
                .or(seen_modseq.max(index.highest_modseq));
        }
        let present = session.uid_search(format!("UID {lo}:*")).await?;
        delta.presence = Some(Presence {
            from: lo,
            uids: present.into_iter().collect(),
        });
    }

    index.apply_delta(delta, cap);
    Ok(index)
}

/// A newest-first slice of a folder: its size, its UIDVALIDITY, the messages
/// and the authserv-id the listing learned for the account, if it did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slice {
    pub exists: u32,
    pub uid_validity: Option<u32>,
    pub messages: Vec<MessageSummary>,
    pub learned_authserv: Option<String>,
}

impl Slice {
    /// The slice as the page `page` of `page_size` messages of `folder`.
    pub fn into_page(
        self,
        folder: &str,
        page: u32,
        page_size: u32,
    ) -> (MessagePage, Option<String>) {
        let page = MessagePage {
            folder: folder.to_string(),
            total: self.exists,
            page,
            page_size,
            uid_validity: self.uid_validity,
            messages: self.messages,
        };
        (page, self.learned_authserv)
    }
}

/// Newest-first `skip..skip + count` of a folder, read from the server (always
/// the truth). With `cache` (the local header index on) the index is synced
/// incrementally first (new UIDs, flags, removals) and previews already in it
/// are not fetched again. The folder's role is resolved once for the whole
/// listing, and every message carries its `sender_verified` verdict.
pub async fn list_slice(
    session: &mut ImapSession,
    folder: &str,
    skip: u32,
    count: u32,
    cache: Option<CacheSync>,
    judge: &Judge,
) -> AppResult<Slice> {
    let mailbox = session.examine(folder).await?;
    let exists = mailbox.exists;
    let mut verdict = Verdict::resolve(session, folder, judge).await?;
    let none = std::collections::HashMap::new();
    let Some((cache, validity)) = cache.as_ref().zip(mailbox.uid_validity) else {
        // No index, or no UIDs to key it on: read from the server only.
        let messages = fetch_slice(session, exists, skip, count, &none, &mut verdict).await?;
        return Ok(Slice {
            exists,
            uid_validity: mailbox.uid_validity,
            messages,
            learned_authserv: verdict.learned,
        });
    };
    let cap = cache.store.cap();
    let mut index = match cache.store.folder(&cache.account_id, folder, validity) {
        Some(prior) => match sync_index(session, &mailbox, prior, cap, &verdict).await {
            Ok(index) => index,
            Err(e @ AppError::Network(_)) => return Err(e),
            // The server refused part of the sync: rebuild from its answer.
            Err(_) => empty_index(validity, &mailbox),
        },
        None => empty_index(validity, &mailbox),
    };

    let known: std::collections::HashMap<u32, String> = index
        .messages
        .iter()
        .filter_map(|m| m.preview.clone().map(|p| (m.uid, p)))
        .collect();
    let messages = fetch_slice(session, exists, skip, count, &known, &mut verdict).await?;
    // Rows are added only next to what the index already holds, so it always
    // covers the newest messages without holes.
    if (skip as usize) <= index.messages.len() {
        index.upsert(messages.clone(), cap);
    }
    if let Err(e) = cache.store.store_folder(&cache.account_id, folder, index) {
        crate::logging::log_error(&cache.account_id, crate::logging::Stage::HeaderIndex, &e);
    }
    Ok(Slice {
        exists,
        uid_validity: Some(validity),
        messages,
        learned_authserv: verdict.learned,
    })
}

/// Unread and total counts through STATUS, which does not select the
/// folder. Folders the server refuses (for example non-selectable ones) are
/// left out; a broken connection is an error.
pub async fn folder_status(
    session: &mut ImapSession,
    folders: &[String],
) -> AppResult<Vec<FolderStatus>> {
    let mut out = Vec::with_capacity(folders.len());
    for path in folders {
        match session.status(path, "(MESSAGES UNSEEN)").await {
            Ok(mailbox) => out.push(FolderStatus {
                path: path.clone(),
                unseen: mailbox.unseen.unwrap_or(0),
                total: mailbox.exists,
            }),
            Err(e) => {
                if let err @ AppError::Network(_) = AppError::from(e) {
                    return Err(err);
                }
            }
        }
    }
    Ok(out)
}

/// The sender as shown in notifications: the name when there is one.
fn sender_label(from: &[Address]) -> String {
    from.first()
        .map(|a| {
            a.name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| a.email.clone())
        })
        .unwrap_or_default()
}

/// The highest UID in the selected folder (0 when it is empty).
pub async fn highest_uid<S: Stream>(session: &mut Session<S>) -> AppResult<u32> {
    let fetches: Vec<Fetch> = session.uid_fetch("*", "(UID)").await?.try_collect().await?;
    Ok(fetches.iter().filter_map(|f| f.uid).max().unwrap_or(0))
}

/// What the watcher fetches for new mail: the envelope, the first bytes for
/// the notification preview and the headers the sender check reads (`From`,
/// `Authentication-Results`); `BODY.PEEK` never sets \Seen.
pub const NEW_MAIL_ITEMS: &str = "(UID FLAGS ENVELOPE BODY.PEEK[HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION FROM AUTHENTICATION-RESULTS)] BODY.PEEK[TEXT]<0.4096>)";

/// Envelopes and previews of the messages above `last_seen` in the selected folder.
/// `uid_validity` is what the SELECT/EXAMINE of this very selection reported;
/// every message carries it so a notification can name the folder generation
/// its UID belongs to. `authserv` is the account's authserv-id (`None` until
/// learned: nobody is verified).
pub async fn fetch_new<S: Stream>(
    session: &mut Session<S>,
    last_seen: u32,
    uid_validity: Option<u32>,
    authserv: Option<&str>,
) -> AppResult<Vec<NewMessage>> {
    let set = format!("{}:*", last_seen.saturating_add(1));
    let fetches: Vec<Fetch> = session
        .uid_fetch(set, NEW_MAIL_ITEMS)
        .await?
        .try_collect()
        .await?;
    let mut found: std::collections::HashMap<u32, NewMessage> = fetches
        .iter()
        .filter_map(|f| {
            let uid = f.uid?;
            if is_deleted(f) {
                return None;
            }
            let envelope = f.envelope();
            let from = addresses(envelope.and_then(|e| e.from.as_ref()));
            Some((
                uid,
                NewMessage {
                    uid,
                    from: sender_label(&from),
                    email: from.first().map(|a| a.email.clone()).unwrap_or_default(),
                    subject: envelope
                        .and_then(|e| e.subject.as_deref())
                        .map(decode_header_value)
                        .unwrap_or_default(),
                    preview: crate::preview::preview_from_parts(
                        f.header().unwrap_or_default(),
                        f.text().unwrap_or_default(),
                    ),
                    // New mail arrives in the INBOX, which is never Junk.
                    check: crate::trusted::SenderCheck::from_headers(
                        f.header().unwrap_or_default(),
                        false,
                        authserv,
                    ),
                    uid_validity,
                },
            ))
        })
        .collect();
    let uids: Vec<u32> = found.keys().copied().collect();
    let fresh: Vec<NewMessage> = crate::watch::new_uids(last_seen, &uids)
        .into_iter()
        .filter_map(|uid| found.remove(&uid))
        .collect();
    Ok(fresh)
}

/// Whether a message is marked `\Deleted` (waiting for an expunge): rules and
/// notifications treat it as gone.
fn is_deleted(fetch: &Fetch) -> bool {
    fetch.flags().any(|f| f == Flag::Deleted)
}

/// The sender, recipients and subject of messages, for evaluating rules
/// (messages marked `\Deleted` are left out).
pub async fn fetch_rule_facts<S: Stream>(
    session: &mut Session<S>,
    uids: &[u32],
) -> AppResult<std::collections::HashMap<u32, crate::rules::Facts>> {
    let mut out = std::collections::HashMap::new();
    for chunk in uids.chunks(200) {
        let fetches: Vec<Fetch> = session
            .uid_fetch(uid_set(chunk)?, "(UID FLAGS ENVELOPE)")
            .await?
            .try_collect()
            .await?;
        for f in &fetches {
            let Some(uid) = f.uid else { continue };
            if is_deleted(f) {
                continue;
            }
            let envelope = f.envelope();
            out.insert(
                uid,
                crate::rules::Facts {
                    from: addresses(envelope.and_then(|e| e.from.as_ref())),
                    to: addresses(envelope.and_then(|e| e.to.as_ref())),
                    subject: envelope
                        .and_then(|e| e.subject.as_deref())
                        .map(decode_header_value)
                        .unwrap_or_default(),
                },
            );
        }
    }
    Ok(out)
}

/// The newest `limit` UIDs in `folder` matching a complete SEARCH program
/// (newest first), with the UIDVALIDITY of the selection they were found in.
/// Only `limit` UIDs are kept and sorted, however many the server reports.
pub async fn search_uids<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    criteria: &str,
    limit: usize,
) -> AppResult<(Vec<u32>, Option<u32>)> {
    let mailbox = session.select(folder).await?;
    // Read the answer response by response, keeping only the newest `limit`.
    let tag = session
        .run_command(format!("UID SEARCH {criteria}"))
        .await?;
    let mut newest = std::collections::BinaryHeap::with_capacity(limit.saturating_add(1).min(1024));
    loop {
        let response = session
            .read_response()
            .await
            .map_err(async_imap::error::Error::Io)?
            .ok_or(async_imap::error::Error::ConnectionLost)?;
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(ids)) => {
                ids.iter()
                    .for_each(|id| keep_newest(&mut newest, limit, *id));
            }
            Response::Done {
                tag: done,
                status,
                outcome,
            } if *done == tag => {
                return match status {
                    Status::Ok => {
                        let mut uids: Vec<u32> =
                            newest.into_iter().map(|Reverse(uid)| uid).collect();
                        uids.sort_unstable_by(|a, b| b.cmp(a));
                        Ok((uids, mailbox.uid_validity))
                    }
                    _ => Err(AppError::Imap(
                        outcome
                            .information
                            .as_deref()
                            .unwrap_or("the search was refused")
                            .to_string(),
                    )),
                };
            }
            _ => {}
        }
    }
}

/// Adds `uid` to a min-heap holding the `limit` largest UIDs seen so far.
fn keep_newest(heap: &mut std::collections::BinaryHeap<Reverse<u32>>, limit: usize, uid: u32) {
    if limit == 0 {
        return;
    }
    heap.push(Reverse(uid));
    if heap.len() > limit {
        heap.pop();
    }
}

/// Server-side search for a fixed flag keyword (`UNSEEN` or `FLAGGED`).
/// Returns the number of matches and the newest `limit` of them.
pub async fn search_flag(
    session: &mut ImapSession,
    folder: &str,
    keyword: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<(u32, Option<u32>, Vec<MessageSummary>)> {
    let verdict = Verdict::resolve(session, folder, judge).await?;
    search_criteria(session, folder, keyword, limit, &verdict).await
}

/// Server-side search with a complete SEARCH program (built by `search::build_criteria`).
/// Returns the number of matches, the folder's UIDVALIDITY and the newest `limit` matches.
async fn search_criteria(
    session: &mut ImapSession,
    folder: &str,
    criteria: &str,
    limit: usize,
    verdict: &Verdict,
) -> AppResult<(u32, Option<u32>, Vec<MessageSummary>)> {
    let mailbox = session.examine(folder).await?;
    let mut uids: Vec<u32> = session.uid_search(criteria).await?.into_iter().collect();
    let found = uids.len() as u32;
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(limit);
    let mut messages = Vec::new();
    if !uids.is_empty() {
        let set = uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, SUMMARY_ITEMS)
            .await?
            .try_collect()
            .await?;
        messages = verdict.summaries(&fetches);
        messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
    }
    Ok((found, mailbox.uid_validity, messages))
}

/// Runs one search over the folders chosen by `scope` in a single account.
/// A failing INBOX fails the call; another folder failing is reported in the
/// second element (its typed error) so the other folders still count.
pub async fn search_account(
    session: &mut ImapSession,
    account_id: &str,
    scope: crate::search::SearchScope,
    criteria: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<(Vec<crate::search::FolderHits>, Vec<AppError>)> {
    let folders = match scope {
        crate::search::SearchScope::Inboxes => Vec::new(),
        crate::search::SearchScope::All => list_folders_mapped(session, &judge.mapping).await?,
    };
    let mut hits = Vec::new();
    let mut errors = Vec::new();
    for path in crate::search::folders_to_search(&folders, scope) {
        let verdict = Verdict::within(judge, &folders, &path);
        match search_criteria(session, &path, criteria, limit, &verdict).await {
            Ok((found, uid_validity, messages)) => hits.push(crate::search::FolderHits {
                account_id: account_id.to_string(),
                folder: path,
                uid_validity,
                found,
                messages,
            }),
            Err(e) if path == crate::unified::INBOX || matches!(e, AppError::Network(_)) => {
                return Err(e);
            }
            Err(e) => errors.push(e),
        }
    }
    Ok((hits, errors))
}

/// Searches the folder on the server and returns the newest matches.
pub async fn search(
    session: &mut ImapSession,
    folder: &str,
    query: &str,
    limit: usize,
    judge: &Judge,
) -> AppResult<MessagePage> {
    let mailbox = session.examine(folder).await?;
    let verdict = Verdict::resolve(session, folder, judge).await?;
    let mut uids: Vec<u32> = session
        .uid_search(format!("CHARSET UTF-8 TEXT {}", quote(query)))
        .await?
        .into_iter()
        .collect();
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.truncate(limit);
    let mut messages = Vec::new();
    if !uids.is_empty() {
        let set = uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let fetches: Vec<Fetch> = session
            .uid_fetch(set, SUMMARY_ITEMS)
            .await?
            .try_collect()
            .await?;
        messages = verdict.summaries(&fetches);
        messages.sort_by_key(|a| std::cmp::Reverse(a.uid));
        attach_previews(session, &mut messages).await?;
    }
    Ok(MessagePage {
        folder: folder.to_string(),
        total: messages.len() as u32,
        page: 0,
        page_size: limit as u32,
        uid_validity: mailbox.uid_validity,
        messages,
    })
}

/// Reads the raw bytes of one message. The ref is checked through
/// [`select_bound`] first (a writable SELECT when the read is meant to mark
/// the message seen, EXAMINE for a `peek`), and the size is checked before the
/// body is downloaded: a message above [`crate::cross_move::MAX_MESSAGE_BYTES`]
/// is refused with [`AppError::TooLarge`] because it would be held in memory.
pub async fn fetch_raw<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    peek: bool,
) -> AppResult<Vec<u8>> {
    select_bound(session, &message.folder_ref(), !peek).await?;
    let uid = message.uid.to_string();
    let metas = uid_fetch_all(session, &uid, "(UID RFC822.SIZE)").await?;
    let size = metas
        .iter()
        .find(|f| f.uid == Some(message.uid))
        .ok_or(AppError::NotFound(not_found::MESSAGE))?
        .size
        .ok_or_else(|| {
            AppError::Imap(
                "The server did not report the message size, so it was not opened".into(),
            )
        })?;
    if size > crate::cross_move::MAX_MESSAGE_BYTES {
        return Err(crate::cross_move::too_large(size));
    }
    let item = if peek { "BODY.PEEK[]" } else { "BODY[]" };
    let fetches = uid_fetch_all(session, &uid, item).await?;
    fetches
        .iter()
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or(AppError::NotFound(not_found::MESSAGE))
}

pub(crate) fn parsed_addresses(addr: Option<&mail_parser::Address<'_>>) -> Vec<Address> {
    addr.map(|a| {
        a.iter()
            .filter_map(|x| {
                Some(Address {
                    name: x.name().map(str::to_owned),
                    email: x.address()?.to_string(),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Remote images of a message in the Junk folder never load, whatever the
/// caller asked for and even for trusted senders: `is_junk` overrides both.
pub fn remote_images_allowed(
    is_junk: bool,
    allow_remote_images: bool,
    sender_trusted: bool,
) -> bool {
    !is_junk && (allow_remote_images || sender_trusted)
}

/// Builds the reader view of a raw RFC 5322 message that lives at `at`.
///
/// Remote images load only when `allow_remote_images` is set or the sender's
/// address is in `trusted_senders` (lowercase; the caller passes only the
/// addresses its `SenderCheck` honours) and never when `is_junk`.
pub fn parse_message(
    raw: &[u8],
    at: &MessageRef,
    allow_remote_images: bool,
    trusted_senders: &[String],
    is_junk: bool,
) -> AppResult<MessageDetail> {
    use base64::Engine;
    use mail_parser::{MessageParser, MimeHeaders};

    let message = MessageParser::default()
        .parse(raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;

    let text = message
        .body_text(0)
        .map(|t| t.into_owned())
        .unwrap_or_default();
    // Use the HTML body only when the message has a real text/html part;
    // mail-parser otherwise synthesizes HTML from the text body.
    let has_html_part = message.html_body.iter().any(|&id| {
        message
            .parts
            .get(id as usize)
            .is_some_and(|p| matches!(p.body, mail_parser::PartType::Html(_)))
    });
    let mut html = match message.body_html(0) {
        Some(h) if has_html_part => h.into_owned(),
        _ => text_to_html(&text),
    };

    let mut attachments = Vec::new();
    for (index, part) in message.attachments().enumerate() {
        let content_type = part
            .content_type()
            .map(|c| match c.subtype() {
                Some(sub) => format!("{}/{}", c.ctype(), sub),
                None => c.ctype().to_string(),
            })
            .unwrap_or_else(|| "application/octet-stream".into());
        // Inline images referenced by Content-ID become data URIs so they
        // render without any network access.
        if let Some(cid) = part.content_id() {
            let reference = format!("cid:{}", cid.trim_matches(|c| c == '<' || c == '>'));
            if content_type.starts_with("image/") && html.contains(&reference) {
                let data = base64::engine::general_purpose::STANDARD.encode(part.contents());
                html = html.replace(&reference, &format!("data:{content_type};base64,{data}"));
                continue;
            }
        }
        attachments.push(AttachmentInfo {
            index,
            filename: part
                .attachment_name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("attachment-{}", index + 1)),
            content_type,
            size: part.contents().len(),
        });
    }

    let from = parsed_addresses(message.from());
    let trusted = from.first().is_some_and(|a| {
        let email = a.email.trim().to_lowercase();
        trusted_senders.contains(&email)
    });
    let allow = remote_images_allowed(is_junk, allow_remote_images, trusted);
    let sanitized = sanitize_html_with(&html, allow);
    let remote_images = match (sanitized.remote_images, allow) {
        (false, _) => RemoteImages::None,
        (true, false) => RemoteImages::Blocked,
        (true, true) => RemoteImages::Shown,
    };

    Ok(MessageDetail {
        message: at.clone(),
        subject: message.subject().unwrap_or_default().to_string(),
        from,
        to: parsed_addresses(message.to()),
        cc: parsed_addresses(message.cc()),
        reply_to: parsed_addresses(message.reply_to()),
        date: message.date().map(|d| d.to_rfc3339()),
        message_id: message.message_id().map(str::to_owned),
        references: message
            .references()
            .as_text_list()
            .map(|l| l.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default(),
        html: sanitized.html,
        text,
        attachments,
        remote_images,
    })
}

/// Returns one attachment's bytes, fetched fresh from the server.
pub async fn get_attachment<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    index: usize,
) -> AppResult<(String, Vec<u8>)> {
    use mail_parser::{MessageParser, MimeHeaders};
    let raw = fetch_raw(session, message, true).await?;
    let parsed = MessageParser::default()
        .parse(&raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;
    let part = parsed
        .attachments()
        .nth(index)
        .ok_or_else(attachment_not_found)?;
    let name = part
        .attachment_name()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("attachment-{}", index + 1));
    Ok((name, part.contents().to_vec()))
}

/// Returns several attachments of one message for forwarding, fetched fresh
/// from the server in a single round trip. Indexes are the ones
/// `get_message` reports.
pub async fn get_attachments<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    indexes: &[usize],
) -> AppResult<Vec<FileAttachment>> {
    use mail_parser::{MessageParser, MimeHeaders};
    let raw = fetch_raw(session, message, true).await?;
    let parsed = MessageParser::default()
        .parse(&raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;
    let mut files = Vec::new();
    for &index in indexes {
        let part = parsed
            .attachments()
            .nth(index)
            .ok_or_else(attachment_not_found)?;
        let name = part
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("attachment-{}", index + 1));
        let content_type = part
            .content_type()
            .map(|c| match c.subtype() {
                Some(sub) => format!("{}/{}", c.ctype(), sub),
                None => c.ctype().to_string(),
            })
            .unwrap_or_else(|| crate::compose::content_type_for(&name));
        files.push(FileAttachment {
            name,
            content_type,
            bytes: part.contents().to_vec(),
        });
    }
    Ok(files)
}

fn attachment_not_found() -> AppError {
    AppError::rejected(invalid::ATTACHMENT_NOT_FOUND, "Attachment not found")
}

/// The UID set of a command; an empty one is an internal precondition (the
/// commands refuse an empty selection before they get here).
fn uid_set(uids: &[u32]) -> AppResult<String> {
    if uids.is_empty() {
        return Err(AppError::Invalid("No messages selected".into()));
    }
    Ok(uids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(","))
}

/// Adds or removes a system flag (`\Seen`, `\Flagged`, ...) on messages of one
/// folder generation (checked by [`select_bound`] before any STORE).
pub async fn set_flag<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    flag: MessageFlag,
    enabled: bool,
) -> AppResult<()> {
    let flag = flag.imap();
    let set = uid_set(uids)?;
    select_bound(session, folder, true).await?;
    let op = if enabled {
        "+FLAGS.SILENT"
    } else {
        "-FLAGS.SILENT"
    };
    // The STORE response stream hides a tagged NO; check the completion instead.
    session
        .run_command_and_check_ok(format!("UID STORE {set} {op} ({flag})"))
        .await?;
    Ok(())
}

/// The refusal for a move that must not fall back to COPY + STORE + EXPUNGE
/// (a notification's Delete button): the server needs the native MOVE command.
pub fn require_native_move(has_move: bool) -> AppResult<()> {
    if has_move {
        Ok(())
    } else {
        Err(AppError::Unsupported(Capability::Move))
    }
}

/// The IMAP verbs a native-only move issues, in order: the (re)select that
/// checks UIDVALIDITY, then `UID MOVE`. Refused when MOVE is not advertised;
/// COPY, STORE and EXPUNGE are never part of the plan.
pub fn native_move_plan(has_move: bool) -> AppResult<&'static [&'static str]> {
    require_native_move(has_move)?;
    Ok(&["SELECT", "UID MOVE"])
}

/// How a move may be carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovePolicy {
    /// `UID MOVE` when the server has it, else COPY + STORE + a targeted UID
    /// EXPUNGE (UIDPLUS). A mailbox-wide EXPUNGE is never used.
    Any,
    /// `UID MOVE` and nothing else (a toast's Delete button): refused without
    /// MOVE, never COPY + STORE + EXPUNGE.
    NativeOnly,
}

/// Why a move did not complete.
#[derive(Debug)]
pub enum MoveError {
    /// Nothing was removed from the source folder.
    Failed(AppError),
    /// The messages were copied and marked `\Deleted` in the source folder,
    /// but the targeted EXPUNGE failed: they are copied, not yet gone.
    MarkedDeleted(AppError),
}

impl From<MoveError> for AppError {
    fn from(error: MoveError) -> Self {
        match error {
            MoveError::Failed(e) | MoveError::MarkedDeleted(e) => e,
        }
    }
}

/// The one move operation: moves `uids` of `folder` to `target`. The folder is
/// selected through [`select_bound`] (before any COPY, STORE or MOVE), so UIDs
/// of another generation are refused with [`AppError::StaleFolder`]. A failed
/// EXPUNGE after a successful COPY and STORE is [`MoveError::MarkedDeleted`].
pub async fn move_messages<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    target: &str,
    policy: MovePolicy,
) -> Result<(), MoveError> {
    let set = uid_set(uids).map_err(MoveError::Failed)?;
    let caps = session
        .capabilities()
        .await
        .map_err(|e| MoveError::Failed(e.into()))?;
    if policy == MovePolicy::NativeOnly {
        native_move_plan(caps.has_str("MOVE")).map_err(MoveError::Failed)?;
    }
    // Never use a mailbox-wide EXPUNGE for moves: it could delete other clients'
    // unrelated messages. Refuse before COPY if targeted expunge is unavailable.
    if !caps.has_str("MOVE") && !caps.has_str("UIDPLUS") {
        return Err(MoveError::Failed(AppError::Unsupported(
            Capability::MoveOrUidplus,
        )));
    }
    let bound = bind(session, folder, true, caps.has_str("UIDPLUS"))
        .await
        .map_err(MoveError::Failed)?;
    if caps.has_str("MOVE") {
        session
            .uid_mv(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
    } else {
        session
            .uid_copy(&set, target)
            .await
            .map_err(|e| MoveError::Failed(e.into()))?;
        expunge_exact(session, &bound, uids).await?;
    }
    Ok(())
}

/// Refuses, before anything is selected, a server that cannot remove just the
/// chosen UIDs: without UIDPLUS a plain EXPUNGE would also remove messages
/// something else marked \Deleted.
async fn require_uidplus<S: Stream>(session: &mut Session<S>) -> AppResult<()> {
    if session.capabilities().await?.has_str("UIDPLUS") {
        Ok(())
    } else {
        Err(AppError::Unsupported(Capability::Uidplus))
    }
}

/// THE removal of messages by UID, used by every delete, empty, cross-account
/// move and draft replacement: flags exactly these UIDs \Deleted and removes
/// exactly them (UID EXPUNGE, never a mailbox-wide one). The [`Bound`] is the
/// proof that the folder generation was checked and UIDPLUS advertised, so
/// nothing is selected or asked again here. Both
/// completions are read, so a refusal is an error and never a silent skip:
/// [`MoveError::Failed`] means nothing was removed (or the connection broke and
/// the outcome is unknown: the error is then a `Network` one),
/// [`MoveError::MarkedDeleted`] means the STORE worked and the server refused
/// the EXPUNGE.
pub async fn expunge_exact<S: Stream>(
    session: &mut Session<S>,
    bound: &Bound,
    uids: &[u32],
) -> Result<(), MoveError> {
    if uids.is_empty() {
        return Err(MoveError::Failed(AppError::Invalid(
            "No messages selected".into(),
        )));
    }
    if !bound.uidplus {
        return Err(MoveError::Failed(AppError::Unsupported(
            Capability::Uidplus,
        )));
    }
    let set = uid_ranges(uids);
    // The STORE response stream hides a tagged NO; the completion is checked instead.
    session
        .run_command_and_check_ok(format!("UID STORE {set} +FLAGS.SILENT (\\Deleted)"))
        .await
        .map_err(|e| MoveError::Failed(e.into()))?;
    session
        .run_command_and_check_ok(format!("UID EXPUNGE {set}"))
        .await
        .map_err(|e| match AppError::from(e) {
            refused @ AppError::Imap(_) => MoveError::MarkedDeleted(refused),
            other => MoveError::Failed(other),
        })
}

/// [`expunge_exact`] for a caller with nothing bound yet (a draft replacement,
/// a cross-account move's source): binds with [`bind_for_removal`] first.
pub async fn remove_exact<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
) -> Result<(), MoveError> {
    let bound = bind_for_removal(session, folder)
        .await
        .map_err(MoveError::Failed)?;
    expunge_exact(session, &bound, uids).await
}

/// What a delete really did, so the interface can say so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeleteOutcome {
    /// Moved to the Trash folder.
    Trashed,
    /// Removed for good (the messages already were in Trash).
    Deleted,
}

/// Moves messages to Trash, or deletes them for good when they already are in
/// Trash (only with UID EXPUNGE; never a mailbox-wide EXPUNGE). With no known
/// Trash it fails with [`AppError::SpecialFolderMissing`] before touching
/// anything: mail is never silently expunged or hidden. Both paths go through
/// [`select_bound`], so another folder generation is refused.
pub async fn delete_messages<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    mapping: &SpecialFolders,
    allow_permanent: bool,
) -> AppResult<DeleteOutcome> {
    uid_set(uids)?;
    // A contested source is refused before anything is listed or selected.
    ensure_source_not_contested(mapping, &folder.folder)?;
    let folders = list_folders_mapped(session, mapping).await?;
    match delete_plan(&folders, &folder.folder)? {
        DeletePlan::MoveTo(trash) => move_messages(session, folder, uids, &trash, MovePolicy::Any)
            .await
            .map(|()| DeleteOutcome::Trashed)
            .map_err(AppError::from),
        DeletePlan::ExpungeInPlace => {
            // Deleting for good needs the user's explicit say-so, decided here and not in the interface.
            if !allow_permanent {
                return Err(AppError::ConfirmPermanent);
            }
            remove_exact(session, folder, uids)
                .await
                .map(|()| DeleteOutcome::Deleted)
                .map_err(AppError::from)
        }
    }
}

/// One step of a spam report, in the order it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpamStep {
    Store(String),
    Move,
}

/// Whether the selected mailbox lets clients set the `$Junk` / `$NotJunk`
/// keywords: PERMANENTFLAGS lists them or `\*` (any new keyword).
pub fn allows_junk_keywords(permanent: &[Flag<'_>]) -> JunkKeywords {
    let wildcard = permanent.iter().any(|f| matches!(f, Flag::MayCreate));
    let listed = |keyword: &str| {
        permanent
            .iter()
            .any(|f| matches!(f, Flag::Custom(name) if name.eq_ignore_ascii_case(keyword)))
    };
    JunkKeywords {
        junk: wildcard || listed("$Junk"),
        not_junk: wildcard || listed("$NotJunk"),
    }
}

/// Which of the two keywords the mailbox lets us store, each decided on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JunkKeywords {
    pub junk: bool,
    pub not_junk: bool,
}

impl JunkKeywords {
    pub const NONE: JunkKeywords = JunkKeywords {
        junk: false,
        not_junk: false,
    };
    pub const ALL: JunkKeywords = JunkKeywords {
        junk: true,
        not_junk: true,
    };
}

/// The steps that report `set` as spam (`spam`) or as not spam, in order:
/// spam marks the messages read, then (only when the mailbox allows the
/// keywords) adds `$Junk` and removes `$NotJunk`; not-spam does the inverse and
/// leaves `\Seen` alone. The move always comes last, after every flag change.
pub fn spam_plan(set: &str, spam: bool, keywords: JunkKeywords) -> Vec<SpamStep> {
    let store = |op: &str, flag: &str| SpamStep::Store(format!("UID STORE {set} {op} ({flag})"));
    let mut steps = Vec::new();
    if spam {
        steps.push(store("+FLAGS.SILENT", "\\Seen"));
    }
    // Each keyword is stored only when PERMANENTFLAGS allows that very keyword (or \*).
    let (add, remove) = if spam {
        (("$Junk", keywords.junk), ("$NotJunk", keywords.not_junk))
    } else {
        (("$NotJunk", keywords.not_junk), ("$Junk", keywords.junk))
    };
    if add.1 {
        steps.push(store("+FLAGS.SILENT", add.0));
    }
    if remove.1 {
        steps.push(store("-FLAGS.SILENT", remove.0));
    }
    steps.push(SpamStep::Move);
    steps
}

/// Reports messages as spam / not spam: binds to the folder generation through
/// [`select_bound`], runs [`spam_plan`] (keywords only when PERMANENTFLAGS allow
/// them), then moves them to `target` with the usual targeted move.
pub async fn report_spam<S: Stream>(
    session: &mut Session<S>,
    folder: &FolderRef,
    uids: &[u32],
    target: &str,
    spam: bool,
) -> AppResult<()> {
    let set = uid_set(uids)?;
    let bound = select_bound(session, folder, true).await?;
    for step in spam_plan(
        &set,
        spam,
        allows_junk_keywords(&bound.mailbox.permanent_flags),
    ) {
        match step {
            SpamStep::Store(command) => {
                session.run_command_and_check_ok(command).await?;
            }
            SpamStep::Move => {
                move_messages(session, folder, uids, target, MovePolicy::Any)
                    .await
                    .map_err(AppError::from)?;
            }
        }
    }
    Ok(())
}

/// The folder a spam report moves to: the resolved Junk, or INBOX for "not spam".
/// Without a known Junk the caller gets [`AppError::SpecialFolderMissing`].
pub fn spam_target(folders: &[Folder], spam: bool) -> AppResult<String> {
    if !spam {
        return Ok("INBOX".into());
    }
    require_role(folders, SpecialRole::Junk).map(|f| f.path.clone())
}

/// Whether `folder` resolves to the Junk role (mapping first, then the server).
/// The INBOX never does (its role cannot be remapped), so it costs no lookup.
pub async fn is_junk_folder<S: Stream>(
    session: &mut Session<S>,
    folder: &str,
    mapping: &SpecialFolders,
) -> AppResult<bool> {
    if same_mailbox(folder, crate::unified::INBOX) {
        return Ok(false);
    }
    let folders = list_folders_mapped(session, mapping).await?;
    Ok(is_junk(&folders, folder))
}

/// Stores a sent message in the Sent folder (manual mapping first). Gmail
/// does this itself. Fails with [`AppError::SpecialFolderMissing`] when no
/// Sent folder is known, so the interface can ask.
pub async fn append_sent(
    session: &mut ImapSession,
    raw: &[u8],
    mapping: &SpecialFolders,
) -> AppResult<()> {
    let folders = list_folders_mapped(session, mapping).await?;
    let sent = require_role(&folders, SpecialRole::Sent)?;
    session
        .append(&sent.path, Some("(\\Seen)"), None, raw)
        .await?;
    Ok(())
}

#[cfg(test)]
mod test_support {
    use super::*;

    pub(super) fn fref(folder: &str, validity: u32) -> FolderRef {
        FolderRef {
            account_id: "a".into(),
            folder: folder.into(),
            uid_validity: validity,
        }
    }

    pub(super) fn folder(path: &str, role: Option<SpecialRole>) -> Folder {
        Folder {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            delimiter: Some("/".into()),
            role,
            selectable: true,
        }
    }

    pub(super) fn at_in(folder: &str, uid: u32) -> MessageRef {
        fref(folder, 1).message(uid)
    }
}

#[cfg(test)]
mod tests {
    use async_imap::imap_proto::{
        BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentDisposition,
        ContentEncoding, ContentType,
    };
    use std::borrow::Cow;

    fn common(
        ty: &'static str,
        subtype: &'static str,
        attachment: bool,
    ) -> BodyContentCommon<'static> {
        BodyContentCommon {
            ty: ContentType {
                ty: Cow::Borrowed(ty),
                subtype: Cow::Borrowed(subtype),
                params: None,
            },
            disposition: attachment.then_some(ContentDisposition {
                ty: Cow::Borrowed("attachment"),
                params: None,
            }),
            language: None,
            location: None,
        }
    }

    fn text(subtype: &'static str) -> BodyStructure<'static> {
        BodyStructure::Text {
            common: common("TEXT", subtype, false),
            other: BodyContentSinglePart {
                id: None,
                md5: None,
                description: None,
                transfer_encoding: ContentEncoding::SevenBit,
                octets: 100,
            },
            lines: 3,
            extension: None,
        }
    }

    fn multipart(
        subtype: &'static str,
        attachment: bool,
        bodies: Vec<BodyStructure<'static>>,
    ) -> BodyStructure<'static> {
        BodyStructure::Multipart {
            common: common("MULTIPART", subtype, attachment),
            bodies,
            extension: None,
        }
    }

    fn sections(bs: &BodyStructure<'_>) -> Vec<String> {
        crate::preview::candidates(&super::part_node(bs))
            .iter()
            .map(|c| c.section_string())
            .collect()
    }

    #[test]
    fn attached_multipart_text_is_never_a_preview_candidate() {
        let mixed = multipart(
            "MIXED",
            false,
            vec![
                text("HTML"),
                multipart("ALTERNATIVE", true, vec![text("PLAIN"), text("HTML")]),
            ],
        );
        assert_eq!(sections(&mixed), vec!["1"]);
        let only_attached = multipart(
            "MIXED",
            false,
            vec![multipart("ALTERNATIVE", true, vec![text("PLAIN")])],
        );
        assert!(sections(&only_attached).is_empty());
        // The same layout without the attachment disposition is inline text.
        let inline = multipart(
            "MIXED",
            false,
            vec![multipart(
                "ALTERNATIVE",
                false,
                vec![text("PLAIN"), text("HTML")],
            )],
        );
        assert_eq!(sections(&inline), vec!["1.1", "1.2"]);
    }

    use super::test_support::{at_in, fref};
    use super::*;
    use crate::error::ErrorKind;

    fn at(uid: u32) -> MessageRef {
        at_in("INBOX", uid)
    }

    #[test]
    fn a_native_move_plan_never_includes_copy_store_or_expunge() {
        let plan = native_move_plan(true).unwrap();
        assert_eq!(plan, ["SELECT", "UID MOVE"]);
        for verb in plan {
            assert!(
                !["COPY", "STORE", "EXPUNGE"]
                    .iter()
                    .any(|bad| verb.contains(bad)),
                "{verb}"
            );
        }
        assert!(
            native_move_plan(false).is_err(),
            "no MOVE: no plan at all, so not even UIDPLUS is used"
        );
    }

    #[test]
    fn a_notification_delete_is_refused_without_native_move() {
        assert!(require_native_move(true).is_ok());
        assert!(matches!(
            require_native_move(false),
            Err(AppError::Unsupported(Capability::Move))
        ));
    }

    #[test]
    fn keep_newest_holds_only_the_largest_uids_while_streaming() {
        let mut heap = std::collections::BinaryHeap::new();
        for uid in [5, 1, 9, 3, 7, 2, 8] {
            keep_newest(&mut heap, 3, uid);
            assert!(heap.len() <= 3, "never more than the limit");
        }
        let mut kept: Vec<u32> = heap.into_iter().map(|Reverse(u)| u).collect();
        kept.sort_unstable();
        assert_eq!(kept, [7, 8, 9]);
        let mut none = std::collections::BinaryHeap::new();
        keep_newest(&mut none, 0, 4);
        assert!(none.is_empty());
    }

    async fn folder_transcript(
        caps: &str,
        list_status: &str,
        mutation: crate::folder_management::Mutation<'_>,
    ) -> (AppResult<()>, Vec<String>) {
        folder_transcript_with(
            caps,
            list_status,
            mutation,
            &crate::model::SpecialFolders::default(),
        )
        .await
    }

    pub(super) async fn folder_transcript_with(
        caps: &str,
        list_status: &str,
        mutation: crate::folder_management::Mutation<'_>,
        mapping: &crate::model::SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(4096);
        let caps = caps.to_owned();
        let list_status = list_status.to_owned();
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 {caps}\r\n{tag} OK capability\r\n")
                } else if command.starts_with("LIST ") {
                    format!(
                        "* LIST (\\HasChildren) \"/\" \"Work\"\r\n* LIST (\\HasNoChildren) \"/\" \"Work/Notes\"\r\n* LIST (\\Sent \\HasNoChildren) \"/\" \"Special\"\r\n{tag} {list_status} list\r\n"
                    )
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let result = mutate_folder(&mut session, mutation, mapping).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[tokio::test]
    async fn folder_roles_use_parsed_list_and_request_special_use() {
        use crate::folder_management::Mutation;
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "OK", Mutation::Rename("Work", "Projects")).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "RENAME \"Work\" \"Projects\""
            ]
        );
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "OK", Mutation::Delete("Special")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
    }

    #[tokio::test]
    async fn folder_refuses_untrusted_roles_but_allows_create() {
        use crate::folder_management::Mutation;
        let (result, commands) = folder_transcript("", "OK", Mutation::Delete("Work")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY"]);
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "NO", Mutation::Rename("Work", "Other")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        let (result, commands) = folder_transcript("", "OK", Mutation::Create("New")).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(commands, ["LIST \"\" *", "CREATE \"New\""]);
    }

    // The server records every command until the client closes the duplex stream.
    async fn move_transcript(capabilities: &str, fail_store: bool) -> (AppResult<()>, Vec<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(4096);
        let capabilities = capabilities.to_owned();
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 {capabilities}\r\n{tag} OK capability\r\n")
                } else if command.starts_with("SELECT ") {
                    format!(
                        "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n{tag} OK [READ-WRITE] done\r\n"
                    )
                } else if fail_store && command.starts_with("UID STORE ") {
                    format!("{tag} NO store failed\r\n")
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let result = move_messages(
            &mut session,
            &fref("INBOX", 7),
            &[7, 9],
            "Archive",
            MovePolicy::Any,
        )
        .await
        .map_err(AppError::from);
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[tokio::test]
    async fn move_uses_uid_move_when_available() {
        let (result, commands) = move_transcript("MOVE UIDPLUS", false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 7,9 \"Archive\""]
        );
    }

    #[tokio::test]
    async fn move_uidplus_fallback_targets_only_selected_uids() {
        let (result, commands) = move_transcript("UIDPLUS", false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID COPY 7,9 \"Archive\"",
                "UID STORE 7,9 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7,9"
            ]
        );
    }

    #[tokio::test]
    async fn move_without_capabilities_refuses_before_select_or_copy() {
        let (result, commands) = move_transcript("", false).await;
        assert!(
            matches!(
                result,
                Err(AppError::Unsupported(Capability::MoveOrUidplus))
            ),
            "{result:?}"
        );
        assert_eq!(commands, ["CAPABILITY"]);
    }

    #[tokio::test]
    async fn move_copy_then_store_failure_does_not_replay_or_expunge() {
        let (result, commands) = move_transcript("UIDPLUS", true).await;
        assert!(result.is_err());
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID COPY 7,9 \"Archive\"",
                "UID STORE 7,9 +FLAGS.SILENT (\\Deleted)"
            ]
        );
    }

    // A server whose SELECT reports `validity`; records every command.
    async fn checked_move_transcript(validity: u32, expected: u32) -> (AppResult<()>, Vec<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n{tag} OK capability\r\n")
                } else if command.starts_with("SELECT ") {
                    format!(
                        "* 3 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\n{tag} OK [READ-WRITE] done\r\n"
                    )
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let result = move_messages(
            &mut session,
            &fref("INBOX", expected),
            &[7],
            "Archive",
            MovePolicy::Any,
        )
        .await
        .map_err(AppError::from);
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[tokio::test]
    async fn move_refuses_a_changed_uidvalidity_before_any_move_or_copy() {
        let (result, commands) = checked_move_transcript(8, 7).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["CAPABILITY", "SELECT \"INBOX\""]);
    }

    #[tokio::test]
    async fn move_with_the_matching_uidvalidity_proceeds() {
        let (result, commands) = checked_move_transcript(7, 7).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 7 \"Archive\""]
        );
    }

    #[test]
    fn a_changed_uidvalidity_refuses_the_request() {
        assert!(validity_matches(7, Some(7)).is_ok());
        assert_eq!(
            validity_matches(7, Some(8)).unwrap_err().kind(),
            ErrorKind::StaleFolder
        );
        assert_eq!(
            validity_matches(7, None).unwrap_err().kind(),
            ErrorKind::StaleFolder
        );
    }

    #[test]
    fn decodes_encoded_words() {
        assert_eq!(decode_header_value(b"=?UTF-8?B?Q2Fmw6k=?="), "Café");
        assert_eq!(decode_header_value(b"=?ISO-8859-1?Q?Se=F1or?="), "Señor");
    }

    #[test]
    fn plain_header_values_pass_through() {
        assert_eq!(decode_header_value(b"Weekly report"), "Weekly report");
        assert_eq!(decode_header_value(b""), "");
    }

    #[test]
    fn quote_escapes_quotes_and_backslashes() {
        assert_eq!(quote("hello"), "\"hello\"");
        assert_eq!(quote(r#"say "hi" \ bye"#), r#""say \"hi\" \\ bye""#);
    }

    #[test]
    fn quote_strips_line_breaks() {
        assert_eq!(quote("a\r\nb"), "\"a  b\"");
    }

    const SIMPLE: &[u8] = b"From: Ana <ana@example.com>\r\nTo: bob@example.com\r\nSubject: =?UTF-8?B?SG9sYQ==?=\r\nMessage-ID: <m1@example.com>\r\nDate: Tue, 1 Jul 2025 10:00:00 +0000\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nLine one\r\n<b>not html</b>\r\n";

    #[test]
    fn parses_plain_text_message_safely() {
        let m = parse_message(SIMPLE, &at(7), false, &[], false).unwrap();
        assert_eq!(m.subject, "Hola");
        assert_eq!(m.from[0].email, "ana@example.com");
        assert_eq!(m.from[0].name.as_deref(), Some("Ana"));
        assert_eq!(m.message_id.as_deref(), Some("m1@example.com"));
        assert!(m.text.contains("Line one"));
        assert!(m.html.contains("&lt;b&gt;not html&lt;/b&gt;"));
        assert_eq!(m.message.uid, 7);
    }

    const HTML_WITH_CID: &[u8] = b"From: a@example.com\r\nSubject: pic\r\nContent-Type: multipart/related; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"cid:logo1\"><img src=\"https://track.example/x.gif\"><script>bad()</script>\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <logo1>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b--\r\n";

    #[test]
    fn inlines_cid_images_and_sanitizes_html() {
        let m = parse_message(HTML_WITH_CID, &at(1), false, &[], false).unwrap();
        assert!(m.html.contains("data:image/png;base64,"));
        assert!(!m.html.contains("track.example"));
        assert!(!m.html.contains("bad()"));
        assert!(m.attachments.is_empty());
    }

    const REMOTE_IMG: &[u8] = b"From: Ana <Ana@Example.com>\r\nSubject: promo\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"https://img.example/p.png\">\r\n";

    #[test]
    fn remote_images_are_blocked_until_allowed_or_trusted() {
        use crate::model::RemoteImages;
        let blocked = parse_message(REMOTE_IMG, &at(1), false, &[], false).unwrap();
        assert_eq!(blocked.remote_images, RemoteImages::Blocked);
        assert!(!blocked.html.contains("img.example"));
        let shown = parse_message(REMOTE_IMG, &at(1), true, &[], false).unwrap();
        assert_eq!(shown.remote_images, RemoteImages::Shown);
        assert!(shown.html.contains("https://img.example/p.png"));
        let trusted = parse_message(
            REMOTE_IMG,
            &at(1),
            false,
            &["ana@example.com".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(trusted.remote_images, RemoteImages::Shown);
        let other = parse_message(
            REMOTE_IMG,
            &at(1),
            false,
            &["bob@example.com".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(other.remote_images, RemoteImages::Blocked);
        let none = parse_message(SIMPLE, &at(1), true, &[], false).unwrap();
        assert_eq!(none.remote_images, RemoteImages::None);
    }
}

#[cfg(test)]
mod folder_role_tests {
    use super::test_support::folder;
    use super::*;

    #[test]
    fn names_map_to_roles_in_many_languages_ignoring_case_and_accents() {
        let cases = [
            ("Deleted Items", SpecialRole::Trash),
            ("PAPELERA", SpecialRole::Trash),
            ("Itens excluídos", SpecialRole::Trash),
            ("itens excluidos", SpecialRole::Trash),
            ("Éléments supprimés", SpecialRole::Trash),
            ("Gelöschte Elemente", SpecialRole::Trash),
            ("Verwijderde items", SpecialRole::Trash),
            ("Bin", SpecialRole::Trash),
            ("Junk E-mail", SpecialRole::Junk),
            ("Correo no deseado", SpecialRole::Junk),
            ("Courrier indésirable", SpecialRole::Junk),
            ("Junk-E-Mail", SpecialRole::Junk),
            ("Drafts", SpecialRole::Drafts),
            ("Entwürfe", SpecialRole::Drafts),
            ("Concepten", SpecialRole::Drafts),
            ("Sent Items", SpecialRole::Sent),
            ("Elementos enviados", SpecialRole::Sent),
            ("Envoyés", SpecialRole::Sent),
            ("Verzonden items", SpecialRole::Sent),
            ("Archivo", SpecialRole::Archive),
            ("Archief", SpecialRole::Archive),
            ("Archiv", SpecialRole::Archive),
            ("[Gmail]/Papelera", SpecialRole::Trash),
            ("INBOX/Sent", SpecialRole::Sent),
        ];
        for (name, role) in cases {
            assert_eq!(name_role(name, Some("/")), Some(role), "{name}");
        }
        assert_eq!(name_role("INBOX.Sent", Some(".")), Some(SpecialRole::Sent));
        assert_eq!(
            name_role("inbox.Drafts", Some(".")),
            Some(SpecialRole::Drafts)
        );
    }

    #[test]
    fn trash_container_must_use_the_advertised_delimiter() {
        assert_eq!(name_role("INBOX.Trash", Some("/")), None);
        assert_eq!(name_role("INBOX/Trash", Some(".")), None);
        assert_eq!(name_role("INBOX.Trash", None), None);
        assert_eq!(
            name_role("INBOX.Trash", Some(".")),
            Some(SpecialRole::Trash)
        );
        assert_eq!(
            name_role("INBOX/Trash", Some("/")),
            Some(SpecialRole::Trash)
        );
    }

    #[test]
    fn nested_or_unknown_names_have_no_role() {
        assert_eq!(name_role("Projects/Sent", Some("/")), None);
        assert_eq!(name_role("INBOX/Work/Trash", Some("/")), None);
        assert_eq!(name_role("Receipts", Some("/")), None);
        assert_eq!(name_role("INBOX", Some("/")), None);
        assert_eq!(name_role("Trash.Old", Some(".")), None);
    }

    #[test]
    fn special_use_flags_win_over_names() {
        let mut list = vec![
            folder("Trash", None),
            folder("Bin2", Some(SpecialRole::Trash)),
            folder("Drafts", None),
            folder("Junk E-mail", None),
        ];
        assign_name_roles(&mut list);
        assert_eq!(list[0].role, None);
        assert_eq!(list[1].role, Some(SpecialRole::Trash));
        assert_eq!(list[2].role, Some(SpecialRole::Drafts));
        assert_eq!(list[3].role, Some(SpecialRole::Junk));
    }

    #[test]
    fn several_name_matches_pick_the_root_folder() {
        let mut list = vec![
            folder("INBOX/Sent", None),
            folder("Enviados", None),
            folder("Sent Items", None),
        ];
        assign_name_roles(&mut list);
        let sent: Vec<_> = list
            .iter()
            .filter(|f| f.role == Some(SpecialRole::Sent))
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(sent, ["Enviados"]);
    }

    #[test]
    fn move_target_uses_the_server_delimiter() {
        assert_eq!(
            move_target("A/Notes", Some("B"), Some("/")).unwrap(),
            "B/Notes"
        );
        assert_eq!(
            move_target("INBOX.A.Notes", Some("INBOX.B"), Some(".")).unwrap(),
            "INBOX.B.Notes"
        );
        assert_eq!(move_target("A/Notes", None, Some("/")).unwrap(), "Notes");
        assert_eq!(
            move_target("A.Notes", Some(""), Some(".")).unwrap(),
            "Notes"
        );
        assert!(move_target("A", Some("A"), Some("/")).is_err());
        assert!(move_target("A", Some("A/B"), Some("/")).is_err());
        assert!(move_target("A", Some("B"), None).is_err());
        assert_eq!(move_target("AB", Some("A"), Some("/")).unwrap(), "A/AB");
    }

    #[test]
    fn only_trash_and_junk_can_be_emptied() {
        assert!(can_empty(Some(SpecialRole::Trash)));
        assert!(can_empty(Some(SpecialRole::Junk)));
        for role in [
            Some(SpecialRole::Inbox),
            Some(SpecialRole::Sent),
            Some(SpecialRole::Drafts),
            Some(SpecialRole::Archive),
            Some(SpecialRole::All),
            None,
        ] {
            assert!(!can_empty(role));
        }
    }

    #[test]
    fn uid_ranges_compress_uids() {
        assert_eq!(uid_ranges(&[9, 1, 2, 3, 7, 10, 2]), "1:3,7,9:10");
        assert_eq!(uid_ranges(&[5]), "5");
    }
}

#[cfg(test)]
mod special_folder_tests {
    use super::test_support::{at_in, folder, fref};
    use super::*;
    use crate::error::ErrorKind;

    fn mapping(role: SpecialRole, path: &str) -> SpecialFolders {
        let mut m = SpecialFolders::default();
        assert!(m.set(role, Some(path.into())));
        m
    }

    #[test]
    fn manual_mapping_beats_special_use_which_beats_names() {
        // "Trash" is only a name; "Bin2" carries SPECIAL-USE; "Basura" is the manual choice.
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", None),
            folder("Bin2", Some(SpecialRole::Trash)),
            folder("Basura", None),
        ];
        assign_name_roles(&mut list);
        apply_special_folders(&mut list, &SpecialFolders::default());
        assert_eq!(
            list[2].role,
            Some(SpecialRole::Trash),
            "SPECIAL-USE beats the name table"
        );
        assert_eq!(list[1].role, None);
        apply_special_folders(&mut list, &mapping(SpecialRole::Trash, "Basura"));
        assert_eq!(
            list[3].role,
            Some(SpecialRole::Trash),
            "manual beats SPECIAL-USE"
        );
        assert_eq!(
            list[2].role, None,
            "the role is taken from the other folder"
        );
        assert_eq!(
            list.iter()
                .filter(|f| f.role == Some(SpecialRole::Trash))
                .count(),
            1
        );
    }

    #[test]
    fn a_path_mapped_to_two_roles_serves_neither_and_stays_protected() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Entwürfe", Some(SpecialRole::Drafts)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Basura", None),
        ];
        let mut both = mapping(SpecialRole::Trash, "Basura");
        assert!(both.set(crate::model::SpecialRole::Drafts, Some("Basura".into())));
        assert_eq!(both.conflicts().len(), 2);
        assert!(both.ensure_distinct().is_err());
        apply_special_folders(&mut list, &both);
        assert!(
            list.iter()
                .all(|f| f.role != Some(SpecialRole::Trash) && f.role != Some(SpecialRole::Drafts)),
            "{list:?}"
        );
        assert_eq!(list[3].role, None);
        // A different, non-conflicting role of the same mapping still applies.
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Entwürfe".into())));
        apply_special_folders(&mut list, &both);
        assert_eq!(list[1].role, Some(SpecialRole::Sent));
    }

    #[tokio::test]
    async fn a_folder_mapped_to_two_roles_cannot_be_renamed_or_deleted() {
        use crate::folder_management::Mutation;
        let mut both = mapping(SpecialRole::Trash, "Work");
        assert!(both.set(crate::model::SpecialRole::Drafts, Some("Work".into())));
        for mutation in [Mutation::Rename("Work", "Other"), Mutation::Delete("Work")] {
            let (result, commands) =
                super::tests::folder_transcript_with("SPECIAL-USE", "OK", mutation, &both).await;
            assert!(result.is_err());
            assert!(
                !commands
                    .iter()
                    .any(|c| c.starts_with("RENAME") || c.starts_with("DELETE")),
                "{commands:?}"
            );
        }
    }

    #[test]
    fn a_mapping_to_a_missing_unselectable_or_inbox_folder_is_ignored() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Container", None),
        ];
        list[2].selectable = false;
        for bad in ["Gone", "Container", "INBOX"] {
            apply_special_folders(&mut list, &mapping(SpecialRole::Trash, bad));
            assert_eq!(list[1].role, Some(SpecialRole::Trash), "{bad}");
            assert_eq!(list[0].role, Some(SpecialRole::Inbox), "{bad}");
        }
    }

    #[test]
    fn unknown_roles_and_blank_paths_are_not_stored() {
        let mut m = SpecialFolders::default();
        assert!(!m.set(crate::model::SpecialRole::Inbox, Some("X".into())));
        assert!(m.set(crate::model::SpecialRole::Trash, Some("  ".into())));
        assert!(m.is_empty());
        assert!(m.set(crate::model::SpecialRole::Sent, Some(" Enviados ".into())));
        assert_eq!(m.get(SpecialRole::Sent), Some("Enviados"));
        assert!(m.set(crate::model::SpecialRole::Sent, None));
        assert!(m.is_empty());
    }

    #[test]
    fn delete_plan_moves_to_trash_expunges_inside_it_and_refuses_without_one() {
        let with = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Basura", Some(SpecialRole::Trash)),
        ];
        assert_eq!(
            delete_plan(&with, "INBOX").unwrap(),
            DeletePlan::MoveTo("Basura".into())
        );
        assert_eq!(
            delete_plan(&with, "Basura").unwrap(),
            DeletePlan::ExpungeInPlace
        );
        let without = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Misc", None),
        ];
        assert!(matches!(
            delete_plan(&without, "INBOX"),
            Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
        ));
        assert_eq!(
            delete_plan(&without, "INBOX")
                .unwrap_err()
                .detail()
                .as_deref(),
            Some("trash")
        );
    }

    async fn delete_transcript(
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_in("INBOX", caps, list, mapping).await
    }

    async fn delete_transcript_in(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_perm(folder, caps, list, mapping, true).await
    }

    async fn delete_transcript_perm(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
        allow_permanent: bool,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_bound(folder, caps, list, mapping, allow_permanent, 7).await
    }

    /// The server's folders have UIDVALIDITY 7.
    async fn delete_transcript_bound(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
        allow_permanent: bool,
        validity: u32,
    ) -> (AppResult<()>, Vec<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(4096);
        let (caps, list) = (caps.to_owned(), list.to_owned());
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 {caps}\r\n{tag} OK capability\r\n")
                } else if command.starts_with("LIST ") {
                    format!("{list}{tag} OK list\r\n")
                } else if command.starts_with("SELECT ") {
                    format!(
                        "* 3 EXISTS\r\n* OK [UIDVALIDITY 7] ok\r\n{tag} OK [READ-WRITE] select\r\n"
                    )
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let result = delete_messages(
            &mut session,
            &fref(folder, validity),
            &[4, 5],
            mapping,
            allow_permanent,
        )
        .await
        .map(|_| ());
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    const NO_TRASH: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura vieja\"\r\n";

    #[tokio::test]
    async fn delete_without_a_known_trash_fails_typed_and_changes_nothing() {
        let (result, commands) =
            delete_transcript("MOVE UIDPLUS", NO_TRASH, &SpecialFolders::default()).await;
        assert!(
            matches!(
                result,
                Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
            ),
            "{result:?}"
        );
        assert!(
            commands
                .iter()
                .all(|c| c.starts_with("LIST ") || c == "CAPABILITY"),
            "{commands:?}"
        );
        assert!(!commands.iter().any(|c| c.contains("STORE")
            || c.contains("EXPUNGE")
            || c.contains("MOVE")
            || c.contains("COPY")
            || c.starts_with("SELECT")));
    }

    #[tokio::test]
    async fn delete_with_a_mapped_trash_moves_there() {
        let (result, commands) = delete_transcript(
            "MOVE UIDPLUS",
            NO_TRASH,
            &mapping(SpecialRole::Trash, "Basura vieja"),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands
                .iter()
                .any(|c| c == "UID MOVE 4,5 \"Basura vieja\""),
            "{commands:?}"
        );
        assert!(!commands.iter().any(|c| c.contains("EXPUNGE")));
    }

    #[tokio::test]
    async fn delete_without_move_copies_then_expunges_only_those_uids() {
        let (result, commands) = delete_transcript(
            "UIDPLUS",
            NO_TRASH,
            &mapping(SpecialRole::Trash, "Basura vieja"),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let tail: Vec<&str> = commands
            .iter()
            .skip_while(|c| !c.starts_with("SELECT"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            tail,
            [
                "SELECT \"INBOX\"",
                "UID COPY 4,5 \"Basura vieja\"",
                "UID STORE 4:5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 4:5"
            ]
        );
    }

    #[tokio::test]
    async fn permanent_delete_without_permission_is_refused_and_changes_nothing() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let (result, commands) = delete_transcript_perm(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            false,
        )
        .await;
        assert!(
            matches!(result, Err(AppError::ConfirmPermanent)),
            "{result:?}"
        );
        assert_eq!(
            AppError::ConfirmPermanent.kind(),
            ErrorKind::ConfirmPermanentDelete
        );
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.contains("MOVE")
                || c.contains("COPY")
                || c.starts_with("SELECT")),
            "{commands:?}"
        );
        // A mapping that makes the source the Trash is refused the same way.
        let list = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura\"\r\n";
        let (result, commands) = delete_transcript_perm(
            "Basura",
            "MOVE UIDPLUS",
            list,
            &mapping(SpecialRole::Trash, "Basura"),
            false,
        )
        .await;
        assert!(
            matches!(result, Err(AppError::ConfirmPermanent)),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        // Moving to Trash needs no permission.
        let (result, commands) = delete_transcript_perm(
            "INBOX",
            "MOVE UIDPLUS",
            list,
            &mapping(SpecialRole::Trash, "Basura"),
            false,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands.iter().any(|c| c.starts_with("UID MOVE 4,5")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn permanent_delete_needs_the_matching_uidvalidity() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mutates = |commands: &[String]| {
            commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE"))
        };
        // Mismatched: selected to compare, but no STORE or EXPUNGE, and the error is the typed one.
        let (result, commands) = delete_transcript_bound(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            true,
            8,
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!mutates(&commands), "{commands:?}");
        // Matching: proceeds with exactly those UIDs.
        let (result, commands) = delete_transcript_bound(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            true,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let tail: Vec<&str> = commands
            .iter()
            .skip_while(|c| !c.starts_with("SELECT"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            tail,
            [
                "SELECT \"Trash\"",
                "UID STORE 4:5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 4:5"
            ]
        );
        // Moving to Trash is bound too: a mismatched validity sends no MOVE or COPY.
        let trash_list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let moves = |commands: &[String]| {
            commands.iter().any(|c| {
                c.contains("MOVE") && c.starts_with("UID")
                    || c.contains("COPY")
                    || c.contains("EXPUNGE")
            })
        };
        let (result, commands) = delete_transcript_bound(
            "INBOX",
            "MOVE UIDPLUS",
            trash_list,
            &SpecialFolders::default(),
            false,
            8,
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!moves(&commands), "{commands:?}");
        let (result, commands) = delete_transcript_bound(
            "INBOX",
            "MOVE UIDPLUS",
            trash_list,
            &SpecialFolders::default(),
            false,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands.iter().any(|c| c == "UID MOVE 4,5 \"Trash\""),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn permanent_delete_in_trash_without_uidplus_is_refused_without_any_mutation() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let (result, commands) =
            delete_transcript_in("Trash", "MOVE", list, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Unsupported(Capability::Uidplus))),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE") || c.starts_with("SELECT")),
            "{commands:?}"
        );
        let (result, commands) =
            delete_transcript_in("Trash", "UIDPLUS", list, &SpecialFolders::default()).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands
                .iter()
                .filter(|c| c.contains("EXPUNGE"))
                .collect::<Vec<_>>(),
            ["UID EXPUNGE 4:5"]
        );
        assert!(!commands.iter().any(|c| c == "EXPUNGE"));
    }

    /// A scripted server: LIST returns `list`, SELECT/EXAMINE report `validity`, UID SEARCH finds UIDs 1 and 2.
    /// With `refuse_return` the extended LIST form is answered NO. Returns the commands it saw.
    fn script_server(
        io: tokio::io::DuplexStream,
        caps: &'static str,
        list: &'static str,
        validity: u32,
        refuse_return: bool,
    ) -> tokio::task::JoinHandle<Vec<String>> {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(io);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 {caps}\r\n{tag} OK capability\r\n")
                } else if command.starts_with("LIST ") {
                    if refuse_return && command.contains("RETURN") {
                        format!("{tag} NO unsupported\r\n")
                    } else {
                        format!("{list}{tag} OK list\r\n")
                    }
                } else if command.starts_with("SELECT ") || command.starts_with("EXAMINE ") {
                    format!("* 2 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\n{tag} OK done\r\n")
                } else if command.starts_with("UID SEARCH ") {
                    format!("* SEARCH 1 2\r\n{tag} OK search\r\n")
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        })
    }

    const TRASH_AND_WORK: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n* LIST (\\HasNoChildren) \"/\" \"Work\"\r\n";

    async fn empty_with(
        caps: &'static str,
        folder: &str,
        expected: u32,
        mapping: &SpecialFolders,
    ) -> (AppResult<u32>, Vec<String>) {
        empty_bounded(caps, folder, expected, 2, mapping).await
    }

    async fn empty_bounded(
        caps: &'static str,
        folder: &str,
        expected: u32,
        max_uid: u32,
        mapping: &SpecialFolders,
    ) -> (AppResult<u32>, Vec<String>) {
        let (client, io) = tokio::io::duplex(4096);
        let server = script_server(io, caps, TRASH_AND_WORK, 5, false);
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let result = empty_folder(&mut session, &fref(folder, expected), max_uid, mapping).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[tokio::test]
    async fn empty_folder_requires_the_confirmed_uidvalidity_and_refuses_another_generation() {
        let (result, commands) =
            empty_with("UIDPLUS", "Trash", 4, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.starts_with("UID SEARCH")),
            "{commands:?}"
        );
        let (result, commands) =
            empty_with("UIDPLUS", "Trash", 5, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 2);
        assert!(
            commands
                .iter()
                .any(|c| c == "UID STORE 1:2 +FLAGS.SILENT (\\Deleted)")
                && commands.iter().any(|c| c == "UID EXPUNGE 1:2"),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn empty_folder_only_looks_at_uids_up_to_the_confirmed_max_uid() {
        // The user confirmed a folder whose highest UID was 9: the search is 1:9, so mail that
        // arrived afterwards (UID 10 and up) can never be flagged or expunged.
        let (result, commands) =
            empty_bounded("UIDPLUS", "Trash", 5, 9, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 2);
        assert!(
            commands.iter().any(|c| c == "UID SEARCH UID 1:9"),
            "{commands:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c == "UID SEARCH ALL" || c == "EXPUNGE"),
            "{commands:?}"
        );
        // An empty confirmed folder (max UID 0) changes nothing.
        let (result, commands) =
            empty_bounded("UIDPLUS", "Trash", 5, 0, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 0);
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.starts_with("UID SEARCH")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn empty_folder_without_uidplus_is_refused_because_it_could_not_honour_the_bound() {
        let (result, commands) = empty_with("", "Trash", 5, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Unsupported(Capability::Uidplus))),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn server_trash_cannot_be_emptied_when_its_path_has_conflicting_manual_roles() {
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        let (result, commands) = empty_with("UIDPLUS", "Trash", 5, &both).await;
        assert!(result.is_err(), "{result:?}");
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn inbox_case_alias_cannot_bypass_contested_source_guards() {
        let list = "* LIST () \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Inbox");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Inbox".into())));
        assert!(ensure_source_not_contested(&both, "INBOX").is_err());
        let (result, commands) = delete_transcript_in("INBOX", "UIDPLUS", list, &both).await;
        assert!(matches!(
            result,
            Err(AppError::Rejected {
                code: invalid::SPECIAL_FOLDER_CONTESTED,
                ..
            })
        ));
        assert!(commands.iter().all(|c| c == "CAPABILITY"), "{commands:?}");
    }

    #[tokio::test]
    async fn delete_refuses_a_contested_source_even_with_separate_trash() {
        let list = "* LIST () \"/\" \"Work\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Work");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Work".into())));
        let (result, commands) = delete_transcript_in("Work", "UIDPLUS", list, &both).await;
        assert!(matches!(
            result,
            Err(AppError::Rejected {
                code: invalid::SPECIAL_FOLDER_CONTESTED,
                ..
            })
        ));
        assert!(
            commands
                .iter()
                .all(|c| c.starts_with("LIST ") || c == "CAPABILITY"),
            "{commands:?}"
        );
    }

    #[test]
    fn moves_from_a_contested_source_are_refused_and_other_sources_pass() {
        let mut both = mapping(SpecialRole::Drafts, "Work");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Work".into())));
        let err = ensure_source_not_contested(&both, "Work").unwrap_err();
        assert!(err.to_string().contains("fix Carpetas especiales first"));
        assert!(ensure_source_not_contested(&both, "INBOX").is_ok());
        assert!(ensure_source_not_contested(&mapping(SpecialRole::Trash, "Work"), "Work").is_ok());
    }

    #[tokio::test]
    async fn delete_does_not_use_a_trash_whose_path_has_conflicting_manual_roles() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        for folder in ["INBOX", "Trash"] {
            let (result, commands) =
                delete_transcript_in(folder, "MOVE UIDPLUS", list, &both).await;
            // From the contested folder itself the guard answers first; from elsewhere Trash is unknown.
            assert!(
                match folder {
                    "Trash" => matches!(
                        result,
                        Err(AppError::Rejected {
                            code: invalid::SPECIAL_FOLDER_CONTESTED,
                            ..
                        })
                    ),
                    _ => matches!(
                        result,
                        Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
                    ),
                },
                "{folder}: {result:?}"
            );
            assert!(
                !commands
                    .iter()
                    .any(|c| c.contains("MOVE") && c.starts_with("UID")
                        || c.contains("STORE")
                        || c.contains("EXPUNGE")
                        || c.contains("COPY")
                        || c.starts_with("SELECT")),
                "{commands:?}"
            );
        }
    }

    #[test]
    fn a_contested_path_keeps_no_detected_role_while_other_paths_keep_theirs() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Spam", Some(SpecialRole::Junk)),
            folder("Entwürfe", Some(SpecialRole::Drafts)),
        ];
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        apply_special_folders(&mut list, &both);
        assert_eq!(list[1].role, None);
        assert_eq!(list[2].role, Some(SpecialRole::Junk));
        assert_eq!(list[0].role, Some(SpecialRole::Inbox));
        assert_eq!(
            list[3].role, None,
            "the contested drafts role is unresolved, not given to another folder"
        );
    }

    #[tokio::test]
    async fn empty_only_applies_to_the_currently_resolved_trash_or_junk() {
        let (result, commands) = empty_with("UIDPLUS", "Work", 5, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Rejected { code, .. }) if code == invalid::FOLDER_NOT_EMPTYABLE),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        // The user mapped Trash to Work: the flagged \Trash folder is no longer the Trash, Work is.
        let remapped = mapping(SpecialRole::Trash, "Work");
        let (result, commands) = empty_with("UIDPLUS", "Trash", 5, &remapped).await;
        assert!(
            matches!(result, Err(AppError::Rejected { code, .. }) if code == invalid::FOLDER_NOT_EMPTYABLE),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        let (result, _) = empty_with("UIDPLUS", "Work", 5, &remapped).await;
        assert_eq!(result.unwrap(), 2);
    }

    #[tokio::test]
    async fn folder_mutations_protect_mapped_special_folders_and_their_ancestors() {
        use crate::folder_management::Mutation;
        let mapped = mapping(SpecialRole::Trash, "Work/Notes");
        for mutation in [
            Mutation::Rename("Work/Notes", "Other"),
            Mutation::Delete("Work/Notes"),
            Mutation::Delete("Work"),
            Mutation::Rename("Work", "Projects"),
        ] {
            let (result, commands) =
                super::tests::folder_transcript_with("SPECIAL-USE", "OK", mutation, &mapped).await;
            assert!(result.is_err());
            assert!(
                !commands
                    .iter()
                    .any(|c| c.starts_with("RENAME") || c.starts_with("DELETE")),
                "{commands:?}"
            );
        }
        // The unflagged "Work/Notes" is an ordinary folder when nothing is mapped.
        let (result, commands) = super::tests::folder_transcript_with(
            "SPECIAL-USE",
            "OK",
            Mutation::Rename("Work/Notes", "Work/Ideas"),
            &SpecialFolders::default(),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(commands.iter().any(|c| c.starts_with("RENAME")));
    }

    async fn roles_with(
        caps: &'static str,
        list: &'static str,
        refuse_return: bool,
    ) -> (Vec<Folder>, Vec<String>) {
        let (client, io) = tokio::io::duplex(4096);
        let server = script_server(io, caps, list, 1, refuse_return);
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let folders = list_folders_mapped(&mut session, &SpecialFolders::default())
            .await
            .unwrap();
        drop(session);
        let mut commands = server.await.unwrap();
        commands.remove(0);
        (folders, commands)
    }

    #[tokio::test]
    async fn roles_request_special_use_so_a_real_trash_beats_a_name_guess() {
        // "Trash" is only a name; "Bin2" is what the server flags as \Trash.
        let list = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Trash\"\r\n* LIST (\\Trash) \"/\" \"Bin2\"\r\n";
        let (folders, commands) = roles_with("SPECIAL-USE", list, false).await;
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        assert_eq!(
            folders
                .iter()
                .find(|f| f.role == Some(SpecialRole::Trash))
                .unwrap()
                .path,
            "Bin2"
        );
        let (_, commands) = roles_with("LIST-EXTENDED", list, false).await;
        assert_eq!(commands[1], "LIST \"\" * RETURN (SPECIAL-USE)");
        let (_, commands) = roles_with("IMAP4rev1", list, false).await;
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" *"]);
        // A server that advertises it but refuses the extended form falls back to a plain LIST.
        let (folders, commands) = roles_with("SPECIAL-USE", list, true).await;
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "LIST \"\" *"
            ]
        );
        assert_eq!(
            folders
                .iter()
                .find(|f| f.role == Some(SpecialRole::Trash))
                .unwrap()
                .path,
            "Bin2"
        );
    }

    // ---- spam reports and Junk remote images ----

    const REMOTE_IMG: &[u8] = b"From: Ana <Ana@Example.com>\r\nSubject: promo\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"https://img.example/p.png\">\r\n";

    #[test]
    fn junk_folder_never_loads_remote_images_even_for_trusted_or_always_show() {
        use crate::model::RemoteImages;
        let trusted = ["ana@example.com".to_string()];
        let junk = parse_message(REMOTE_IMG, &at_in("Junk", 1), true, &trusted, true).unwrap();
        assert_eq!(junk.remote_images, RemoteImages::Blocked);
        assert!(!junk.html.contains("img.example"));
        let trusted_only =
            parse_message(REMOTE_IMG, &at_in("Junk", 1), false, &trusted, true).unwrap();
        assert_eq!(trusted_only.remote_images, RemoteImages::Blocked);
        let inbox = parse_message(REMOTE_IMG, &at_in("INBOX", 1), false, &trusted, false).unwrap();
        assert_eq!(inbox.remote_images, RemoteImages::Shown);
        assert!(
            remote_images_allowed(false, true, false) && remote_images_allowed(false, false, true)
        );
        assert!(!remote_images_allowed(true, true, true));
        assert!(!remote_images_allowed(false, false, false));
    }

    #[test]
    fn junk_keywords_need_permanentflags_with_them_or_a_wildcard() {
        use async_imap::types::Flag;
        let kw = |junk, not_junk| JunkKeywords { junk, not_junk };
        assert_eq!(allows_junk_keywords(&[]), JunkKeywords::NONE);
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::Flagged, Flag::Custom("$Forwarded".into())]),
            JunkKeywords::NONE
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::Custom("$Junk".into())]),
            kw(true, false)
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Custom("$NotJunk".into())]),
            kw(false, true)
        );
        assert_eq!(
            allows_junk_keywords(&[
                Flag::Custom("$junk".into()),
                Flag::Custom("$notjunk".into())
            ]),
            JunkKeywords::ALL
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::MayCreate]),
            JunkKeywords::ALL
        );
    }

    #[test]
    fn spam_plan_orders_flags_before_the_move_and_gates_keywords() {
        use SpamStep::{Move, Store};
        let st = |c: &str| Store(c.to_owned());
        assert_eq!(
            spam_plan("4,5", true, JunkKeywords::ALL),
            [
                st("UID STORE 4,5 +FLAGS.SILENT (\\Seen)"),
                st("UID STORE 4,5 +FLAGS.SILENT ($Junk)"),
                st("UID STORE 4,5 -FLAGS.SILENT ($NotJunk)"),
                Move
            ]
        );
        assert_eq!(
            spam_plan("4,5", true, JunkKeywords::NONE),
            [st("UID STORE 4,5 +FLAGS.SILENT (\\Seen)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, JunkKeywords::ALL),
            [
                st("UID STORE 4 +FLAGS.SILENT ($NotJunk)"),
                st("UID STORE 4 -FLAGS.SILENT ($Junk)"),
                Move
            ]
        );
        assert_eq!(spam_plan("4", false, JunkKeywords::NONE), [Move]);
        // Each keyword is gated on its own, in both directions.
        let only_junk = JunkKeywords {
            junk: true,
            not_junk: false,
        };
        let only_not_junk = JunkKeywords {
            junk: false,
            not_junk: true,
        };
        let seen = st("UID STORE 4 +FLAGS.SILENT (\\Seen)");
        assert_eq!(
            spam_plan("4", true, only_junk),
            [seen.clone(), st("UID STORE 4 +FLAGS.SILENT ($Junk)"), Move]
        );
        assert_eq!(
            spam_plan("4", true, only_not_junk),
            [seen, st("UID STORE 4 -FLAGS.SILENT ($NotJunk)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, only_junk),
            [st("UID STORE 4 -FLAGS.SILENT ($Junk)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, only_not_junk),
            [st("UID STORE 4 +FLAGS.SILENT ($NotJunk)"), Move]
        );
    }

    #[test]
    fn spam_target_is_the_resolved_junk_or_inbox_and_asks_when_missing() {
        let with = vec![
            folder("INBOX", None),
            folder("Correo no deseado", Some(SpecialRole::Junk)),
        ];
        assert_eq!(spam_target(&with, true).unwrap(), "Correo no deseado");
        assert_eq!(spam_target(&with, false).unwrap(), "INBOX");
        let without = vec![folder("INBOX", None)];
        assert!(matches!(
            spam_target(&without, true),
            Err(AppError::SpecialFolderMissing(SpecialRole::Junk))
        ));
        assert_eq!(spam_target(&without, false).unwrap(), "INBOX");
    }

    async fn spam_transcript(
        select_extra: &str,
        spam: bool,
        validity: u32,
    ) -> (AppResult<()>, Vec<String>) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, server) = tokio::io::duplex(4096);
        let select_extra = select_extra.to_owned();
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(" ").unwrap();
                commands.push(command.to_owned());
                let response = if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 MOVE\r\n{tag} OK capability\r\n")
                } else if command.starts_with("SELECT ") {
                    format!(
                        "* 3 EXISTS\r\n{select_extra}* OK [UIDVALIDITY 7] ok\r\n{tag} OK [READ-WRITE] select\r\n"
                    )
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let (folder, target) = if spam {
            ("INBOX", "Junk")
        } else {
            ("Junk", "INBOX")
        };
        let result =
            report_spam(&mut session, &fref(folder, validity), &[4, 5], target, spam).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    #[tokio::test]
    async fn spam_report_sets_keywords_before_moving_when_permanentflags_allow() {
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen \\*)] flags\r\n", true, 7).await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID STORE 4,5 +FLAGS.SILENT ($Junk)",
                "UID STORE 4,5 -FLAGS.SILENT ($NotJunk)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
        let (result, commands) = spam_transcript(
            "* OK [PERMANENTFLAGS (\\Seen $NotJunk)] flags\r\n",
            false,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        // Only $NotJunk is advertised: $Junk is not touched.
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT ($NotJunk)",
                "UID MOVE 4,5 \"INBOX\""
            ]
        );
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen $Junk)] flags\r\n", true, 7).await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID STORE 4,5 +FLAGS.SILENT ($Junk)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
    }

    #[tokio::test]
    async fn spam_report_skips_keywords_when_permanentflags_forbid_them() {
        let (result, commands) = spam_transcript(
            "* OK [PERMANENTFLAGS (\\Seen \\Flagged)] flags\r\n",
            true,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
    }

    #[tokio::test]
    async fn spam_report_on_a_changed_uidvalidity_changes_nothing() {
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen \\*)] flags\r\n", true, 8).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(
            !commands.iter().any(|c| c.starts_with("UID ")),
            "{commands:?}"
        );
    }
}

/// Every operation that acts on UIDs the interface sent goes through
/// `select_bound`: another UIDVALIDITY is refused before any FETCH, STORE,
/// COPY, MOVE or EXPUNGE.
#[cfg(test)]
mod bound_tests {
    use super::test_support::fref;
    use super::*;
    use crate::error::ErrorKind;
    use tokio::io::DuplexStream;

    const BODY: &str = "Subject: x\r\n\r\nbody";

    fn folder(validity: u32) -> FolderRef {
        fref("INBOX", validity)
    }

    /// A server whose folders report UIDVALIDITY `validity` and whose messages are `size` bytes.
    async fn scripted<T, F, Fut>(validity: u32, size: u32, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        scripted_refusing("", validity, size, run).await
    }

    /// [`scripted`] where every command starting with `refuse` is answered NO.
    async fn scripted_refusing<T, F, Fut>(
        refuse: &'static str,
        validity: u32,
        size: u32,
        run: F,
    ) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let (client, io) = tokio::io::duplex(8192);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(io);
            let mut read = BufReader::new(read);
            let mut commands = Vec::new();
            loop {
                let mut line = String::new();
                if read.read_line(&mut line).await.unwrap() == 0 {
                    break;
                }
                let (tag, command) = line.trim_end().split_once(' ').unwrap();
                commands.push(command.to_owned());
                let response = if !refuse.is_empty() && command.starts_with(refuse) {
                    format!("{tag} NO refused\r\n")
                } else if command == "CAPABILITY" {
                    format!("* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n{tag} OK capability\r\n")
                } else if command.starts_with("SELECT ") || command.starts_with("EXAMINE ") {
                    format!(
                        "* 3 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\n{tag} OK [READ-WRITE] done\r\n"
                    )
                } else if command.starts_with("UID FETCH ") && command.contains("RFC822.SIZE") {
                    format!("* 1 FETCH (UID 5 RFC822.SIZE {size})\r\n{tag} OK fetch\r\n")
                } else if command.starts_with("UID FETCH ") {
                    format!(
                        "* 1 FETCH (UID 5 BODY[] {{{}}}\r\n{BODY})\r\n{tag} OK fetch\r\n",
                        BODY.len()
                    )
                } else if command.starts_with("LIST ") {
                    format!(
                        "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren \\Trash) \"/\" \"Trash\"\r\n* LIST (\\HasNoChildren \\Junk) \"/\" \"Spam\"\r\n{tag} OK list\r\n"
                    )
                } else if command.starts_with("UID SEARCH ") {
                    format!("* SEARCH 5\r\n{tag} OK search\r\n")
                } else {
                    format!("{tag} OK done\r\n")
                };
                write.write_all(response.as_bytes()).await.unwrap();
            }
            commands
        });
        let session = async_imap::Client::new(client)
            .login("user", "password")
            .await
            .unwrap();
        let (result, session) = run(session).await;
        drop(session);
        let mut commands = server.await.unwrap();
        assert!(commands.remove(0).starts_with("LOGIN "));
        (result, commands)
    }

    fn touches_messages(commands: &[String]) -> bool {
        commands
            .iter()
            .any(|c| c.starts_with("UID ") || c == "EXPUNGE")
    }

    #[tokio::test]
    async fn select_bound_returns_the_mailbox_or_the_typed_stale_error() {
        let (ok, commands) = scripted(7, 10, |mut s| async move {
            (
                select_bound(&mut s, &folder(7), true)
                    .await
                    .map(|m| m.mailbox.exists),
                s,
            )
        })
        .await;
        assert_eq!(ok.unwrap(), 3);
        assert_eq!(commands, ["SELECT \"INBOX\""]);
        let (stale, commands) = scripted(8, 10, |mut s| async move {
            (select_bound(&mut s, &folder(7), false).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(stale.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["EXAMINE \"INBOX\""]);
    }

    #[tokio::test]
    async fn reading_a_message_is_bound_and_a_peek_never_selects_writable() {
        let message = folder(7).message(5);
        let peeked = message.clone();
        let (raw, commands) = scripted(7, BODY.len() as u32, |mut s| async move {
            (fetch_raw(&mut s, &peeked, true).await, s)
        })
        .await;
        assert_eq!(raw.unwrap(), BODY.as_bytes());
        assert_eq!(
            commands,
            [
                "EXAMINE \"INBOX\"",
                "UID FETCH 5 (UID RFC822.SIZE)",
                "UID FETCH 5 BODY.PEEK[]"
            ]
        );
        // Opening (not a peek) marks it seen: a writable SELECT and BODY[].
        let opened = message.clone();
        let (raw, commands) = scripted(7, BODY.len() as u32, |mut s| async move {
            (fetch_raw(&mut s, &opened, false).await, s)
        })
        .await;
        assert!(raw.is_ok());
        assert_eq!(
            commands,
            [
                "SELECT \"INBOX\"",
                "UID FETCH 5 (UID RFC822.SIZE)",
                "UID FETCH 5 BODY[]"
            ]
        );
    }

    #[tokio::test]
    async fn reading_attachments_or_a_message_of_another_generation_fetches_nothing() {
        let stale = folder(6).message(5);
        for peek in [true, false] {
            let stale = stale.clone();
            let (result, commands) = scripted(7, 10, |mut s| async move {
                (fetch_raw(&mut s, &stale, peek).await, s)
            })
            .await;
            assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
            assert!(!touches_messages(&commands), "{commands:?}");
        }
        let one = stale.clone();
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (get_attachment(&mut s, &one, 0).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (get_attachments(&mut s, &stale, &[0]).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn a_message_above_the_size_cap_is_refused_before_its_body_is_downloaded() {
        let message = folder(7).message(5);
        let refused = message.clone();
        let (result, commands) = scripted(
            7,
            crate::cross_move::MAX_MESSAGE_BYTES + 1,
            |mut s| async move { (fetch_raw(&mut s, &refused, false).await, s) },
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::TooLarge);
        assert_eq!(
            commands,
            ["SELECT \"INBOX\"", "UID FETCH 5 (UID RFC822.SIZE)"]
        );
        // Exactly at the cap is still opened.
        let (result, _) = scripted(
            7,
            crate::cross_move::MAX_MESSAGE_BYTES,
            |mut s| async move { (fetch_raw(&mut s, &message, true).await, s) },
        )
        .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn flags_and_folder_wide_changes_are_refused_on_another_generation() {
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[5], MessageFlag::Seen, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
        // The same call on the right generation stores exactly that flag.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[5], MessageFlag::Flagged, false).await,
                s,
            )
        })
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["SELECT \"INBOX\"", "UID STORE 5 -FLAGS.SILENT (\\Flagged)"]
        );
        // No UIDs is refused before anything is selected.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[], MessageFlag::Seen, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Invalid);
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[tokio::test]
    async fn a_native_only_move_is_refused_on_another_generation_and_never_copies() {
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                move_messages(&mut s, &folder(7), &[5], "Trash", MovePolicy::NativeOnly)
                    .await
                    .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["CAPABILITY", "SELECT \"INBOX\""]);
    }

    /// A server that refuses the EXPUNGE after the STORE worked: the failure is
    /// surfaced as "marked deleted" (never hidden), and an exact set is used.
    #[tokio::test]
    async fn a_refused_expunge_is_surfaced_not_hidden() {
        let (result, commands) = scripted_refusing("UID EXPUNGE", 7, 10, |mut s| async move {
            (remove_exact(&mut s, &folder(7), &[5, 6, 9]).await, s)
        })
        .await;
        assert!(
            matches!(result, Err(MoveError::MarkedDeleted(AppError::Imap(_)))),
            "{result:?}"
        );
        assert_eq!(
            uid_commands(&commands),
            [
                "UID STORE 5:6,9 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 5:6,9"
            ]
        );
    }

    #[tokio::test]
    async fn a_refused_store_removes_nothing_and_another_generation_is_refused_first() {
        let (result, commands) = scripted_refusing("UID STORE", 7, 10, |mut s| async move {
            (remove_exact(&mut s, &folder(7), &[5]).await, s)
        })
        .await;
        assert!(
            matches!(result, Err(MoveError::Failed(AppError::Imap(_)))),
            "{result:?}"
        );
        assert!(
            !commands.iter().any(|c| c.contains("EXPUNGE")),
            "{commands:?}"
        );
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (remove_exact(&mut s, &folder(7), &[5]).await, s)
        })
        .await;
        assert!(
            matches!(result, Err(MoveError::Failed(AppError::StaleFolder))),
            "{result:?}"
        );
        assert!(!touches_messages(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn the_role_lookup_is_one_function_and_asks_when_the_role_is_unknown() {
        let (result, _) = scripted(
            7,
            10,
            |mut s| async move { (list_folders(&mut s).await, s) },
        )
        .await;
        let folders = result.unwrap();
        assert_eq!(
            by_role(&folders, SpecialRole::Trash).map(|f| f.path.as_str()),
            Some("Trash")
        );
        assert_eq!(role_at(&folders, "Spam"), Some(SpecialRole::Junk));
        assert!(matches!(
            require_role(&folders, SpecialRole::Sent),
            Err(AppError::SpecialFolderMissing(SpecialRole::Sent))
        ));
    }

    /// A broken connection while fetching previews is an error (the session
    /// must be dropped), while a server refusal only leaves previews unknown.
    #[tokio::test]
    async fn previews_propagate_a_broken_connection_and_skip_a_refusal() {
        let summary = || MessageSummary {
            uid: 5,
            subject: String::new(),
            from: Vec::new(),
            to: Vec::new(),
            date: None,
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: false,
        };
        let (result, _) = scripted_refusing("UID FETCH", 7, 10, |mut s| async move {
            let mut rows = vec![summary()];
            (attach_previews(&mut s, &mut rows).await.map(|()| rows), s)
        })
        .await;
        assert_eq!(result.unwrap()[0].preview, None);
        assert!(matches!(unless_refused::<()>(Ok(())), Ok(Some(()))));
        assert!(matches!(
            unless_refused::<()>(Err(AppError::Imap("NO".into()))),
            Ok(None)
        ));
        assert!(matches!(
            unless_refused::<()>(Err(AppError::closed())),
            Err(AppError::Network(_))
        ));
    }

    fn uid_commands(commands: &[String]) -> Vec<&str> {
        commands
            .iter()
            .map(String::as_str)
            .filter(|c| c.starts_with("UID "))
            .collect()
    }

    #[tokio::test]
    async fn a_move_and_a_spam_report_are_refused_on_another_generation_before_any_uid_command() {
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                move_messages(&mut s, &folder(7), &[5], "Trash", MovePolicy::Any)
                    .await
                    .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (report_spam(&mut s, &folder(7), &[5], "Spam", true).await, s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["SELECT \"INBOX\""]);
        // On the right generation the same move is one UID MOVE.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                move_messages(&mut s, &folder(7), &[5], "Trash", MovePolicy::Any)
                    .await
                    .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert!(result.is_ok(), "{result:?}");
        let moves = uid_commands(&commands);
        assert!(
            moves.len() == 1 && moves[0].starts_with("UID MOVE 5 "),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn deleting_is_refused_on_another_generation_and_a_permanent_delete_needs_the_confirmation()
     {
        let mapping = &crate::model::SpecialFolders::default();
        // INBOX -> Trash is a move: bound by select_bound before UID MOVE.
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                delete_messages(&mut s, &folder(7), &[5], mapping, false).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Inside Trash it is permanent: refused without the confirmation, nothing selected.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                delete_messages(&mut s, &fref("Trash", 7), &[5], mapping, false).await,
                s,
            )
        })
        .await;
        assert_eq!(
            result.unwrap_err().kind(),
            ErrorKind::ConfirmPermanentDelete
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.starts_with("UID ")),
            "{commands:?}"
        );
        // Confirmed, but another generation: still nothing is flagged or expunged.
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                delete_messages(&mut s, &fref("Trash", 7), &[5], mapping, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
    }

    #[tokio::test]
    async fn emptying_a_folder_is_bound_to_its_generation_and_to_the_confirmed_max_uid() {
        let mapping = &crate::model::SpecialFolders::default();
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (empty_folder(&mut s, &fref("Trash", 7), 5, mapping).await, s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Only UIDs up to the confirmed maximum are searched, flagged and expunged.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (empty_folder(&mut s, &fref("Trash", 7), 5, mapping).await, s)
        })
        .await;
        assert_eq!(result.unwrap(), 1);
        assert_eq!(
            uid_commands(&commands),
            [
                "UID SEARCH UID 1:5",
                "UID STORE 5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 5"
            ]
        );
        // Nothing was confirmed (an empty folder): nothing is searched or removed.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (empty_folder(&mut s, &fref("Trash", 7), 0, mapping).await, s)
        })
        .await;
        assert_eq!(result.unwrap(), 0);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Only Trash and Junk can be emptied.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (empty_folder(&mut s, &folder(7), 5, mapping).await, s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Invalid);
        assert!(
            !commands.iter().any(|c| c.starts_with("SELECT")),
            "{commands:?}"
        );
    }

    #[test]
    fn starttls_waits_for_no_second_greeting_after_the_upgrade() {
        assert!(greeting_follows_handshake(&Security::Tls));
        assert!(!greeting_follows_handshake(&Security::StartTls));
    }

    #[tokio::test]
    async fn folder_snapshot_reports_the_generation_and_the_highest_uid() {
        let (snapshot, commands) = scripted(7, 10, |mut s| async move {
            (folder_snapshot(&mut s, "INBOX").await, s)
        })
        .await;
        let snapshot = snapshot.unwrap();
        assert_eq!((snapshot.count, snapshot.uid_validity), (3, 7));
        // Without UIDNEXT in the answer the highest UID is read from the server.
        assert_eq!(snapshot.max_uid, 5);
        assert_eq!(
            commands.first().map(String::as_str),
            Some("EXAMINE \"INBOX\"")
        );
    }
}

#[cfg(test)]
mod sender_verdict_tests {
    use super::*;

    const AUTHSERV: &str = "mx.mailhost.test";

    fn judge(authserv: Option<&str>) -> Judge {
        Judge {
            authserv: authserv.map(str::to_owned),
            mapping: SpecialFolders::default(),
            folders: None,
        }
    }

    fn headers(from: &str, results: &[&str]) -> Vec<u8> {
        let mut raw = String::new();
        for r in results {
            raw.push_str(&format!("Authentication-Results: {r}\r\n"));
        }
        raw.push_str(&format!("From: {from}\r\n\r\n"));
        raw.into_bytes()
    }

    #[test]
    fn a_dmarc_pass_stated_by_the_accounts_authserv_id_verifies_the_sender() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), false);
        let pass = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(v.verified(&pass));
    }

    #[test]
    fn a_forged_header_without_the_accounts_authserv_id_verifies_nothing() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), false);
        let forged = headers(
            "Ana <ana@example.com>",
            &["evil.example.net; dmarc=pass header.from=example.com"],
        );
        assert!(!v.verified(&forged));
        // With the account's id still unknown nobody is verified, forged or not.
        let unknown = Verdict::new(&judge(None), false);
        let real = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(!unknown.verified(&real));
    }

    #[test]
    fn junk_is_never_verified() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), true);
        let pass = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(!v.verified(&pass));
    }

    #[test]
    fn a_listing_learns_the_authserv_id_and_judges_its_own_page_with_it() {
        let page: Vec<Vec<u8>> = ["a.com", "b.com", "c.com", "a.com", "b.com"]
            .iter()
            .map(|d| {
                headers(
                    &format!("x@{d}"),
                    &[&format!("mx.mailhost.test; dmarc=pass header.from={d}")],
                )
            })
            .collect();
        let refs: Vec<&[u8]> = page.iter().map(Vec::as_slice).collect();
        let mut v = Verdict::new(&judge(None), false);
        v.learn_from(&refs);
        assert_eq!(v.learned.as_deref(), Some(AUTHSERV));
        assert!(v.verified(&page[0]));
        // Too few messages or too few domains learn nothing and verify nothing.
        let mut few = Verdict::new(&judge(None), false);
        few.learn_from(&refs[..4]);
        assert_eq!(few.learned, None);
        assert!(!few.verified(&page[0]));
        // A known id is never replaced by a learned one.
        let mut known = Verdict::new(&judge(Some("other.test")), false);
        known.learn_from(&refs);
        assert_eq!(known.learned, None);
        assert_eq!(known.authserv.as_deref(), Some("other.test"));
    }

    #[test]
    fn a_folder_listed_as_junk_is_judged_as_junk() {
        let folders = vec![
            crate::imap::test_support::folder("INBOX", Some(SpecialRole::Inbox)),
            crate::imap::test_support::folder("Spam", Some(SpecialRole::Junk)),
        ];
        let j = judge(Some(AUTHSERV));
        assert!(Verdict::within(&j, &folders, "Spam").in_junk);
        assert!(!Verdict::within(&j, &folders, "INBOX").in_junk);
    }
}

//! Folder roles, special-folder mapping and folder listing/management commands.

use async_imap::Session;
use async_imap::imap_proto::{MailboxDatum, Response, Status};
use async_imap::types::NameAttribute;

use super::bound::bind_for_removal;
use super::capabilities::Capabilities;
use super::listing::highest_uid;
use super::mutations::expunge_exact;
use super::{Stream, uid_ranges};
use crate::error::{AppError, AppResult, Capability, invalid};
use crate::message_ref::FolderRef;
use crate::model::{Folder, FolderSnapshot, SpecialFolders, SpecialRole, same_mailbox};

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

/// Moves a folder under another parent (or the root) with one RENAME.
pub async fn move_folder<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    folder: &str,
    parent: Option<&str>,
    mapping: &SpecialFolders,
) -> AppResult<()> {
    let folders = list_folders_mapped(session, caps, mapping).await?;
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
        caps,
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
    caps: &Capabilities,
    folder: &FolderRef,
    max_uid: u32,
    mapping: &SpecialFolders,
) -> AppResult<u32> {
    ensure_source_not_contested(mapping, &folder.folder)?;
    let folders = list_folders_mapped(session, caps, mapping).await?;
    if !can_empty(role_at(&folders, &folder.folder)) {
        return Err(AppError::rejected(
            invalid::FOLDER_NOT_EMPTYABLE,
            "Only Trash and Junk folders can be emptied",
        ));
    }
    let bound = bind_for_removal(session, caps, folder).await?;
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
    caps: &Capabilities,
    mutation: crate::folder_management::Mutation<'_>,
    mapping: &SpecialFolders,
) -> AppResult<()> {
    use crate::folder_management::{self, Mailbox, Mutation};

    let destructive = !matches!(mutation, Mutation::Create(_));
    if destructive && !caps.special_use {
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
pub async fn list_folders<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
) -> AppResult<Vec<Folder>> {
    list_folders_mapped(session, caps, &SpecialFolders::default()).await
}

/// Folders with roles resolved as: manual mapping > SPECIAL-USE > name table.
/// SPECIAL-USE attributes are requested explicitly when the server advertises
/// SPECIAL-USE or LIST-EXTENDED, so a real \Trash beats a name guess.
pub async fn list_folders_mapped<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    mapping: &SpecialFolders,
) -> AppResult<Vec<Folder>> {
    let special_use = caps.special_use || caps.list_extended;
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

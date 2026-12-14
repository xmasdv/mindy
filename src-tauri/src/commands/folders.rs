//! Folders: listing, special-folder mapping, create / rename / move / delete,
//! emptying and marking read. Folder-level changes that act on the messages a
//! folder holds take a [`FolderRef`] (the generation the user saw).

use std::time::Duration;

use tauri::State;

use crate::error::{AppError, AppResult, invalid};
use crate::imap;
use crate::message_ref::FolderRef;
use crate::model::{
    Folder, FolderSnapshot, FolderStatus, SpecialFolders, SpecialFoldersInfo, SpecialRole,
};
use crate::state::AppState;

/// Emptying or marking a very large folder takes longer than one page read.
const BULK_TIMEOUT: Duration = Duration::from_secs(180);

#[tauri::command]
pub async fn list_folders(
    state: State<'_, AppState>,
    account_id: String,
) -> AppResult<Vec<Folder>> {
    let mapping = state.account(&account_id).await?.special_folders;
    let folders = state
        .with_session(&account_id, |s, caps| {
            let mapping = mapping.clone();
            Box::pin(async move { imap::list_folders_mapped(s, caps, &mapping).await })
        })
        .await?;
    // What reading a message later judges its folder by (Junk or not).
    state.remember_folders(&account_id, &folders).await;
    Ok(folders)
}

/// The saved manual special-folder mapping and what automatic detection finds
/// without it (to label "Automático (…)" choices).
#[tauri::command]
pub async fn get_special_folders(
    state: State<'_, AppState>,
    account_id: String,
) -> AppResult<SpecialFoldersInfo> {
    let mapping = state.account(&account_id).await?.special_folders;
    let folders = state
        .with_session(&account_id, |s, caps| Box::pin(imap::list_folders(s, caps)))
        .await?;
    let mut detected = SpecialFolders::default();
    for role in SpecialRole::MAPPABLE {
        let found = imap::by_role(&folders, role);
        detected.set(role, found.map(|f| f.path.clone()));
    }
    Ok(SpecialFoldersInfo { mapping, detected })
}

/// Saves the mapping. Every chosen path must be a selectable folder of the
/// account; otherwise nothing is saved. A missing role means automatic.
#[tauri::command]
pub async fn set_special_folders(
    state: State<'_, AppState>,
    account_id: String,
    mapping: SpecialFolders,
) -> AppResult<()> {
    state.account(&account_id).await?;
    mapping.ensure_distinct()?;
    if !mapping.is_empty() {
        let folders = state
            .with_session(&account_id, |s, caps| Box::pin(imap::list_folders(s, caps)))
            .await?;
        for role in SpecialRole::MAPPABLE {
            if let Some(path) = mapping.get(role)
                && !folders
                    .iter()
                    .any(|f| f.path == path && f.selectable && f.role != Some(SpecialRole::Inbox))
            {
                return Err(AppError::rejected(
                    invalid::SPECIAL_FOLDER_UNKNOWN,
                    format!("“{path}” is not a folder of this account"),
                ));
            }
        }
    }
    state.set_special_folders(&account_id, mapping).await
}

#[tauri::command]
pub async fn create_folder(
    state: State<'_, AppState>,
    account_id: String,
    name: String,
) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    let result = state
        .with_session_once(&account_id, |s, caps| {
            let (name, mapping) = (name.clone(), mapping.clone());
            Box::pin(async move {
                imap::mutate_folder(
                    s,
                    caps,
                    crate::folder_management::Mutation::Create(&name),
                    &mapping,
                )
                .await
            })
        })
        .await;
    // Folders were created, renamed or removed: the roles are read again.
    state.forget_folders(&account_id);
    result
}

#[tauri::command]
pub async fn rename_folder(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    name: String,
) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    let result = state
        .with_session_once(&account_id, |s, caps| {
            let (folder, name, mapping) = (folder.clone(), name.clone(), mapping.clone());
            Box::pin(async move {
                imap::mutate_folder(
                    s,
                    caps,
                    crate::folder_management::Mutation::Rename(&folder, &name),
                    &mapping,
                )
                .await
            })
        })
        .await;
    // Folders were created, renamed or removed: the roles are read again.
    state.forget_folders(&account_id);
    result
}

#[tauri::command]
pub async fn delete_folder(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    let result = state
        .with_session_once(&account_id, |s, caps| {
            let (folder, mapping) = (folder.clone(), mapping.clone());
            Box::pin(async move {
                imap::mutate_folder(
                    s,
                    caps,
                    crate::folder_management::Mutation::Delete(&folder),
                    &mapping,
                )
                .await
            })
        })
        .await;
    // Folders were created, renamed or removed: the roles are read again.
    state.forget_folders(&account_id);
    result
}

#[tauri::command]
pub async fn move_folder(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    parent: Option<String>,
) -> AppResult<()> {
    let mapping = state.account(&account_id).await?.special_folders;
    let result = state
        .with_session_once(&account_id, |s, caps| {
            let (folder, parent, mapping) = (folder.clone(), parent.clone(), mapping.clone());
            Box::pin(async move {
                imap::move_folder(s, caps, &folder, parent.as_deref(), &mapping).await
            })
        })
        .await;
    // Folders were created, renamed or removed: the roles are read again.
    state.forget_folders(&account_id);
    result
}

/// What the "empty folder" confirmation is bound to: the message count, the
/// UIDVALIDITY and the highest UID at the moment of the confirmation.
#[tauri::command]
pub async fn folder_snapshot(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
) -> AppResult<FolderSnapshot> {
    state
        .with_session(&account_id, |s, _| {
            let folder = folder.clone();
            Box::pin(async move { imap::folder_snapshot(s, &folder).await })
        })
        .await
}

/// Permanently deletes the messages of the resolved Trash or Junk folder that
/// the user confirmed: only that generation (`folder.uidValidity`) and only the
/// UIDs up to `max_uid` (from `folder_snapshot`), so mail that arrived after the
/// confirmation is never touched.
#[tauri::command]
pub async fn empty_folder(
    state: State<'_, AppState>,
    folder: FolderRef,
    max_uid: u32,
) -> AppResult<u32> {
    let mapping = state.account(&folder.account_id).await?.special_folders;
    state
        .with_session_once_for(&folder.account_id, BULK_TIMEOUT, |s, caps| {
            let (folder, mapping) = (folder.clone(), mapping.clone());
            Box::pin(async move { imap::empty_folder(s, caps, &folder, max_uid, &mapping).await })
        })
        .await
}

/// Marks every unread message of the named folder as read. It names the folder
/// and no generation: it only touches messages that are unread at that moment.
#[tauri::command]
pub async fn mark_folder_read(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
) -> AppResult<u32> {
    state
        .with_session_for(&account_id, BULK_TIMEOUT, |s, _| {
            let folder = folder.clone();
            Box::pin(async move { imap::mark_folder_read(s, &folder).await })
        })
        .await
}

/// Unread and total counts for folders, through IMAP STATUS.
#[tauri::command]
pub async fn folder_status(
    state: State<'_, AppState>,
    account_id: String,
    folders: Vec<String>,
) -> AppResult<Vec<FolderStatus>> {
    state
        .with_background_session(&account_id, |s, _| {
            let folders = folders.clone();
            Box::pin(async move { imap::folder_status(s, &folders).await })
        })
        .await
}

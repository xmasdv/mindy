//! Sending identities (per account). No mailbox access.

use tauri::State;

use crate::error::AppResult;
use crate::identities::{Identity, IdentityStore};
use crate::state::AppState;

#[tauri::command]
pub async fn list_identities(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
) -> AppResult<Vec<Identity>> {
    state.account(&account_id).await?;
    store.list(&account_id)
}

#[tauri::command]
pub async fn save_identity(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
    identity: Identity,
) -> AppResult<Identity> {
    state.account(&account_id).await?;
    store.save(&account_id, identity)
}

#[tauri::command]
pub async fn delete_identity(
    state: State<'_, AppState>,
    store: State<'_, IdentityStore>,
    account_id: String,
    id: String,
) -> AppResult<()> {
    state.account(&account_id).await?;
    store.delete(&account_id, &id)
}

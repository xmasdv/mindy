//! Signatures. The image handling lives in `signature_images`; these commands
//! only call its public functions.

use tauri::AppHandle;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::error::{AppError, AppResult, invalid};
use crate::signature_images::{self, ImageFailure, LocalImage};
use crate::signatures::{DefaultScope, OptimizeSummary, Signature, SignatureStore, Signatures};
use crate::state::AppState;

#[tauri::command]
pub fn list_signatures(store: State<'_, SignatureStore>) -> AppResult<Signatures> {
    store.list()
}

#[tauri::command]
pub async fn save_signature(
    store: State<'_, SignatureStore>,
    signature: Signature,
    skip_images: Option<Vec<String>>,
) -> AppResult<SavedSignature> {
    let (signature, image_failures, replacements) = store
        .save_with_images_report(signature, &skip_images.unwrap_or_default())
        .await?;
    Ok(SavedSignature {
        signature,
        image_failures,
        replacements,
    })
}

/// The saved signature (its canonical HTML, images embedded) plus the images
/// that could not be embedded.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct SavedSignature {
    #[serde(flatten)]
    signature: Signature,
    image_failures: Vec<ImageFailure>,
    /// Exact `src` changes the save made, to apply to the editor's current document.
    replacements: Vec<crate::signature_images::ImageReplacement>,
}

/// Lets the user pick a local image for a signature; `None` when cancelled.
#[tauri::command]
pub async fn pick_signature_image(app: AppHandle) -> AppResult<Option<LocalImage>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::rejected(invalid::IMAGE_UNREADABLE, e.to_string()))?;
    tokio::task::spawn_blocking(move || signature_images::local_image(&path))
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?
        .map(Some)
}

/// Embeds remote images and re-encodes oversized ones in every saved signature.
#[tauri::command]
pub async fn optimize_signatures(store: State<'_, SignatureStore>) -> AppResult<OptimizeSummary> {
    store.optimize_all().await
}

#[tauri::command]
pub fn delete_signature(store: State<'_, SignatureStore>, id: String) -> AppResult<()> {
    store.delete(&id)
}

#[tauri::command]
pub async fn set_default_signature(
    state: State<'_, AppState>,
    store: State<'_, SignatureStore>,
    account_id: String,
    signature_id: Option<String>,
    // "new", "reply" or "both" (also when absent).
    kind: Option<String>,
) -> AppResult<()> {
    state.account(&account_id).await?;
    let scope = DefaultScope::parse(kind.as_deref())?;
    store.set_default_for(&account_id, signature_id.as_deref(), scope)
}

//! Attachments and message export: saving, opening and exporting what the
//! server holds. Every message is named by a [`MessageRef`] and fetched through
//! `imap::fetch_raw`, so another folder generation is refused (`StaleFolder`)
//! before anything is downloaded. Nothing is written until the user chose a
//! destination, and every written file goes through the Windows scan.

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt;

use crate::attachment_safety::{self, BlockReason, Risk, ScanOutcome};
use crate::error::{AppError, AppResult, invalid};
use crate::imap;
use crate::language::{Language, Locale};
use crate::logging::{Stage, log_note};
use crate::message_ref::MessageRef;
use crate::state::AppState;

/// Scanner signature (`scan_and_mark` in production, a mock in tests).
type Scanner = fn(&std::path::Path, Option<&str>) -> Result<ScanOutcome, String>;
/// Mark-of-the-Web writer (`write_mark_of_the_web` in production).
type Marker = fn(&std::path::Path) -> std::io::Result<()>;
/// In-memory AMSI scanner signature (`scan_bytes_amsi` in production, a mock in tests).
type AmsiScanner = fn(&str, &[u8]) -> Result<ScanOutcome, String>;

/// Title, body and button labels (save anyway, cancel) of the confirmation
/// shown before writing a risky file. `None` for a safe name.
fn risk_prompt(risk: &Risk, locale: Locale) -> Option<(String, String, String, String)> {
    let es = locale == Locale::Es419;
    let title = if es {
        "Este archivo puede ser peligroso"
    } else {
        "This file may be dangerous"
    };
    let trust = if es {
        "Guárdalo solo si confías en quien lo envía."
    } else {
        "Only save it if you trust the sender."
    };
    let body = match risk {
        Risk::Safe => return None,
        Risk::DoubleExtension { shown, real } if es => {
            format!("Parece un .{shown} pero en realidad es un .{real}. {trust}")
        }
        Risk::DoubleExtension { shown, real } => {
            format!("It looks like a .{shown} but is actually a .{real}. {trust}")
        }
        Risk::Dangerous { ext } if es => {
            format!("Es un archivo .{ext}, un tipo que puede ejecutar código en tu equipo. {trust}")
        }
        Risk::Dangerous { ext } => {
            format!("This is a .{ext} file, a type that can run code on your computer. {trust}")
        }
        Risk::Executable if es => {
            format!("Este archivo tiene permisos de ejecución en tu equipo. {trust}")
        }
        Risk::Executable => {
            format!("This file is marked as executable on your computer. {trust}")
        }
    };
    let (ok, cancel) = if es {
        ("Guardar igual", "Cancelar")
    } else {
        ("Save anyway", "Cancel")
    };
    Some((title.into(), body, ok.into(), cancel.into()))
}

/// Native warning dialog (blocking: call from a blocking thread). True = save anyway.
fn native_confirm(app: &AppHandle, locale: Locale, risk: &Risk) -> bool {
    let Some((title, body, ok, cancel)) = risk_prompt(risk, locale) else {
        return true;
    };
    app.dialog()
        .message(body)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(ok, cancel))
        .blocking_show()
}

/// The `blocked_attachment` detail when a blocked file could not be removed.
const UNDELETABLE: &str = "undeletable";

/// Runs the scan on a file just written. A block removes the file and returns
/// `blocked_attachment` whose detail is the [`BlockReason`] code, or
/// `undeletable` when the file could not be removed either. If
/// the scan itself fails, the Mark-of-the-Web is written here; if that fails
/// too the file is treated as blocked. Success always means either a clean
/// scan or a written Mark-of-the-Web.
fn enforce_scan(
    path: &std::path::Path,
    source: &str,
    scan: Scanner,
    mark: Marker,
) -> AppResult<()> {
    let blocked = |reason: BlockReason| -> AppError {
        // Only "not found" means the file is gone; any other error means it may remain.
        let remains = match std::fs::remove_file(path) {
            Ok(()) => false,
            Err(e) => e.kind() != std::io::ErrorKind::NotFound,
        };
        AppError::BlockedAttachment(if remains {
            UNDELETABLE.into()
        } else {
            reason.code().into()
        })
    };
    match scan(path, Some(source)) {
        Ok(ScanOutcome::Clean) => Ok(()),
        Ok(ScanOutcome::Blocked(reason)) => Err(blocked(reason)),
        Err(_) => {
            log_note(
                "-",
                Stage::AttachmentScan,
                "the Windows scan was unavailable",
            );
            mark(path).map_err(|_| blocked(BlockReason::Unverified))
        }
    }
}

/// Writes `bytes` to `path`, then has Windows scan and mark it (blocking thread).
async fn write_scanned(
    path: &std::path::Path,
    bytes: &[u8],
    source: &str,
    scan: Scanner,
    mark: Marker,
) -> AppResult<()> {
    tokio::fs::write(path, bytes)
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?;
    let (p, src) = (path.to_path_buf(), source.to_string());
    tokio::task::spawn_blocking(move || enforce_scan(&p, &src, scan, mark))
        .await
        .map_err(|e| AppError::Storage(e.to_string()))?
}

/// Saves to the path the user picked. The EFFECTIVE file name (the one chosen
/// in the picker) is classified; a risky one needs `confirm` (run on a
/// blocking thread) to return true, otherwise nothing is written (`false`).
async fn save_checked<C>(
    path: &std::path::Path,
    bytes: &[u8],
    confirm: C,
    scan: Scanner,
    mark: Marker,
) -> AppResult<bool>
where
    C: FnOnce(Risk) -> bool + Send + 'static,
{
    let risk = attachment_safety::assess_path(path);
    if risk != Risk::Safe {
        let ok = tokio::task::spawn_blocking(move || confirm(risk))
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        if !ok {
            return Ok(false);
        }
    }
    write_scanned(path, bytes, "mail", scan, mark).await?;
    Ok(true)
}

/// One attachment's name and bytes, fetched fresh through the bound read
/// (`imap::get_attachment` → `fetch_raw` → `select_bound`).
async fn fetch_attachment(
    state: &AppState,
    message: &MessageRef,
    index: usize,
) -> AppResult<(String, Vec<u8>)> {
    state
        .with_session(&message.account_id, |s, _| {
            let message = message.clone();
            Box::pin(async move { imap::get_attachment(s, &message, index).await })
        })
        .await
}

/// Maximum size accepted when saving an inline image from the message reader (25 MiB).
pub const MAX_INLINE_IMAGE_BYTES: usize = 25 * 1024 * 1024;

/// Safe image extensions allowed for the suggested filename in [`save_inline_image`].
const SAFE_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "avif"];

/// Validates raw inline-image bytes before opening the save dialog: rejects
/// empty payloads and payloads above [`MAX_INLINE_IMAGE_BYTES`].
fn validate_inline_image_bytes(bytes: &[u8]) -> AppResult<()> {
    if bytes.is_empty() {
        return Err(AppError::rejected(
            invalid::IMAGE_UNREADABLE,
            "Inline image payload is empty",
        ));
    }
    if bytes.len() > MAX_INLINE_IMAGE_BYTES {
        return Err(AppError::rejected(
            invalid::IMAGE_TOO_BIG,
            "Inline image exceeds the 25 MiB size limit",
        ));
    }
    Ok(())
}

/// Sanitizes a suggested inline-image filename for the native save dialog,
/// reusing [`attachment_safety::safe_attachment_name`] and guaranteeing a
/// non-hidden name with a safe image extension (defaulting to `image.png`).
fn sanitize_inline_image_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "image.png".to_string();
    }
    let cleaned = attachment_safety::safe_attachment_name(trimmed);
    let cleaned = cleaned.trim_start_matches(['.', ' ']);
    if cleaned.is_empty()
        || (cleaned == "attachment" && !trimmed.eq_ignore_ascii_case("attachment"))
    {
        return "image.png".to_string();
    }
    let candidate = match cleaned.rsplit_once('.') {
        Some((stem, ext)) if SAFE_IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) => {
            let stem = stem.trim_matches(['.', ' ']);
            let stem = if stem.is_empty() { "image" } else { stem };
            format!("{stem}.{}", ext.to_ascii_lowercase())
        }
        Some((stem, _)) => {
            let stem = stem.trim_matches(['.', ' ']);
            let stem = if stem.is_empty() { "image" } else { stem };
            format!("{stem}.png")
        }
        None => format!("{cleaned}.png"),
    };
    attachment_safety::safe_attachment_name(&candidate)
}

/// Saves an inline image from the message reader to a path the user picks.
/// Enforces [`MAX_INLINE_IMAGE_BYTES`], sanitizes the suggested filename, and
/// writes through Mindy's [`attachment_safety`] flow (confirming risky names
/// and applying Windows Attachment Manager scan / Mark-of-the-Web).
#[tauri::command]
pub async fn save_inline_image(
    app: AppHandle,
    bytes: Vec<u8>,
    suggested_name: String,
) -> AppResult<Option<String>> {
    validate_inline_image_bytes(&bytes)?;
    let file_name = sanitize_inline_image_name(&suggested_name);

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(file_name)
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::rejected(invalid::SAVE_LOCATION, e.to_string()))?;
    let locale = app.state::<Language>().read();
    let handle = app.clone();
    let saved = save_checked(
        &path,
        &bytes,
        move |risk| native_confirm(&handle, locale, &risk),
        attachment_safety::scan_and_mark,
        attachment_safety::write_mark_of_the_web,
    )
    .await?;
    Ok(saved.then(|| path.to_string_lossy().into_owned()))
}

/// Saves an attachment to a path the user picks (risky names are confirmed).
#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    message: MessageRef,
    index: usize,
) -> AppResult<Option<String>> {
    let (name, bytes) = fetch_attachment(&state, &message, index).await?;

    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(attachment_safety::safe_attachment_name(&name))
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::rejected(invalid::SAVE_LOCATION, e.to_string()))?;
    let locale = app.state::<Language>().read();
    let handle = app.clone();
    let saved = save_checked(
        &path,
        &bytes,
        move |risk| native_confirm(&handle, locale, &risk),
        attachment_safety::scan_and_mark,
        attachment_safety::write_mark_of_the_web,
    )
    .await?;
    Ok(saved.then(|| path.to_string_lossy().into_owned()))
}

/// Checks attachment risk, runs an in-memory AMSI content scan before writing
/// anything to disk, stages the file into a fresh temp directory, and runs the
/// Attachment Manager scan + Mark-of-the-Web.
fn stage_and_scan_for_open(
    root: &std::path::Path,
    name: &str,
    bytes: &[u8],
    amsi: AmsiScanner,
    scan: Scanner,
    mark: Marker,
) -> AppResult<std::path::PathBuf> {
    if attachment_safety::assess(name) != Risk::Safe {
        return Err(AppError::BlockedAttachment(
            crate::attachment_open::DANGEROUS_TYPE.into(),
        ));
    }
    match amsi(name, bytes) {
        Ok(ScanOutcome::Clean) => {}
        Ok(ScanOutcome::Blocked(reason)) => {
            log_note(
                "-",
                Stage::AttachmentScan,
                "attachment blocked by AMSI before opening",
            );
            return Err(AppError::BlockedAttachment(reason.code().into()));
        }
        Err(_) => {
            log_note(
                "-",
                Stage::AttachmentScan,
                "AMSI scan unavailable; falling back to Attachment Manager",
            );
        }
    }
    let path = crate::attachment_open::stage(root, name, bytes)?;
    if attachment_safety::assess_path(&path) != Risk::Safe {
        let _ = std::fs::remove_file(&path);
        return Err(AppError::BlockedAttachment(
            crate::attachment_open::DANGEROUS_TYPE.into(),
        ));
    }
    enforce_scan(&path, "mail", scan, mark)?;
    Ok(path)
}

/// Opens an attachment with the default app. The bytes are scanned with AMSI
/// in memory before writing to Mindy's own temp folder; executables and
/// threats are refused.
#[tauri::command]
pub async fn open_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    message: MessageRef,
    index: usize,
) -> AppResult<()> {
    let (name, bytes) = fetch_attachment(&state, &message, index).await?;
    let path = tokio::task::spawn_blocking(move || {
        stage_and_scan_for_open(
            &crate::attachment_open::open_root(),
            &name,
            &bytes,
            attachment_safety::scan_bytes_amsi,
            attachment_safety::scan_and_mark,
            attachment_safety::write_mark_of_the_web,
        )
    })
    .await
    .map_err(|e| AppError::Storage(e.to_string()))??;
    app.opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
        .map_err(|e| AppError::rejected(invalid::OPEN_FAILED, e.to_string()))
}

/// Save the server's original bytes only after the user chooses a destination.
#[tauri::command]
pub async fn export_message(
    app: AppHandle,
    state: State<'_, AppState>,
    message: MessageRef,
) -> AppResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let filter = app.state::<Language>().read().export_filter();
    app.dialog()
        .file()
        .set_file_name("message.eml")
        .add_filter(filter, &["eml"])
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let path = rx
        .await
        .ok()
        .flatten()
        .map(|picked| {
            picked
                .into_path()
                .map_err(|e| AppError::rejected(invalid::SAVE_LOCATION, e.to_string()))
        })
        .transpose()?;
    export_selected(
        path,
        || async {
            state
                .with_session(&message.account_id, |s, _| {
                    let message = message.clone();
                    Box::pin(async move { imap::fetch_raw(s, &message, true).await })
                })
                .await
        },
        attachment_safety::scan_and_mark,
        attachment_safety::write_mark_of_the_web,
    )
    .await
}

/// Fetches the message and writes it to the chosen path through
/// [`write_scanned`] (Windows scan and Mark-of-the-Web, like every saved file).
/// Nothing is fetched or written when the user cancelled.
async fn export_selected<F, Fut>(
    path: Option<std::path::PathBuf>,
    fetch: F,
    scan: Scanner,
    mark: Marker,
) -> AppResult<Option<String>>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = AppResult<Vec<u8>>>,
{
    let Some(path) = path else { return Ok(None) };
    let bytes = fetch().await?;
    write_scanned(&path, &bytes, "mail", scan, mark).await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::NetCause;

    #[tokio::test]
    async fn export_cancel_does_not_fetch_or_write() {
        let result = export_selected(
            None,
            || async { panic!("cancel must not fetch") },
            scan_clean,
            mark_ok,
        )
        .await
        .unwrap();
        assert_eq!(result, None);
    }

    #[tokio::test]
    async fn export_writes_exact_original_bytes() {
        let dir = std::env::temp_dir().join(format!("mindy-export-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("original.eml");
        let original = b"Subject: synthetic\r\nX-Test: \xff\r\n\r\nbody\x00\r\n".to_vec();
        let expected = original.clone();
        let saved = export_selected(
            Some(path.clone()),
            || async move { Ok(original) },
            scan_clean,
            mark_ok,
        )
        .await
        .unwrap();
        assert_eq!(saved, Some(path.to_string_lossy().into_owned()));
        assert_eq!(tokio::fs::read(&path).await.unwrap(), expected);
        tokio::fs::remove_file(path).await.unwrap();
        tokio::fs::remove_dir(dir).await.unwrap();
    }

    #[tokio::test]
    async fn export_failed_fetch_preserves_existing_destination() {
        let dir = std::env::temp_dir().join(format!(
            "mindy-export-failure-test-{}",
            uuid::Uuid::new_v4()
        ));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("existing.eml");
        let original = b"synthetic existing bytes\x00\xff\r\n";
        tokio::fs::write(&path, original).await.unwrap();
        let result = export_selected(
            Some(path.clone()),
            || async {
                Err(AppError::network(
                    NetCause::Other,
                    "synthetic fetch failure",
                ))
            },
            scan_clean,
            mark_ok,
        )
        .await;
        let retained = tokio::fs::read(&path).await.unwrap();
        tokio::fs::remove_file(path).await.unwrap();
        tokio::fs::remove_dir(dir).await.unwrap();
        assert!(
            matches!(result, Err(AppError::Network(ref net)) if net.message == "synthetic fetch failure")
        );
        assert_eq!(retained, original);
    }

    #[test]
    fn attachment_names_cannot_escape_the_chosen_folder() {
        for raw in ["../../etc/passwd", "..\\..\\boot.ini"] {
            let name = attachment_safety::safe_attachment_name(raw);
            assert!(!name.contains(['/', '\\']), "{name}");
        }
        assert_eq!(
            attachment_safety::safe_attachment_name("report.pdf"),
            "report.pdf"
        );
        assert_eq!(attachment_safety::safe_attachment_name(".."), "attachment");
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mindy-scan-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    fn scan_clean(_: &std::path::Path, hint: Option<&str>) -> Result<ScanOutcome, String> {
        assert_eq!(hint, Some("mail"));
        Ok(ScanOutcome::Clean)
    }
    fn scan_blocked(_: &std::path::Path, _: Option<&str>) -> Result<ScanOutcome, String> {
        Ok(ScanOutcome::Blocked(BlockReason::Antivirus))
    }
    fn scan_fails(_: &std::path::Path, _: Option<&str>) -> Result<ScanOutcome, String> {
        Err("service unavailable".into())
    }
    fn mark_ok(_: &std::path::Path) -> std::io::Result<()> {
        Ok(())
    }
    fn mark_fails(_: &std::path::Path) -> std::io::Result<()> {
        Err(std::io::Error::other("stream not supported"))
    }

    #[tokio::test]
    async fn clean_scan_keeps_the_saved_file() {
        let dir = scratch("clean");
        let path = dir.join("ok.pdf");
        write_scanned(&path, b"data", "mail", scan_clean, mark_ok)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn blocked_scan_removes_the_file_and_reports_the_reason() {
        let dir = scratch("blocked");
        let path = dir.join("bad.exe");
        let err = write_scanned(&path, b"data", "mail", scan_blocked, mark_ok)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some("antivirus"));
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn an_exported_message_is_scanned_and_removed_when_blocked() {
        let dir = scratch("export-blocked");
        let path = dir.join("message.eml");
        let err = export_selected(
            Some(path.clone()),
            || async { Ok(b"Subject: x\r\n\r\n".to_vec()) },
            scan_blocked,
            mark_ok,
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn blocked_file_that_cannot_be_deleted_says_so() {
        // A directory at the path cannot be removed with remove_file.
        let dir = scratch("undeletable");
        let path = dir.join("stuck");
        std::fs::create_dir(&path).unwrap();
        let err = enforce_scan(&path, "mail", scan_blocked, mark_ok).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some(UNDELETABLE));
        std::fs::remove_dir(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn failed_scan_with_mark_of_the_web_keeps_the_file() {
        let dir = scratch("fails");
        let path = dir.join("x.pdf");
        write_scanned(&path, b"data", "mail", scan_fails, mark_ok)
            .await
            .unwrap();
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn failed_scan_and_failed_mark_of_the_web_is_blocked() {
        let dir = scratch("fails-mark");
        let path = dir.join("x.pdf");
        let err = write_scanned(&path, b"data", "mail", scan_fails, mark_fails)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some("unverified"));
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn risky_name_with_declined_confirmation_writes_nothing() {
        let dir = scratch("declined");
        let path = dir.join("invoice.exe");
        let saved = save_checked(&path, b"MZ", |_| false, scan_clean, mark_ok)
            .await
            .unwrap();
        assert!(!saved);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn effective_name_is_classified_after_the_user_edits_it() {
        // Original attachment was "report.pdf"; the user typed a different name.
        for (name, expect) in [
            ("invoice.exe.", Risk::Dangerous { ext: "exe".into() }),
            ("report.exe", Risk::Dangerous { ext: "exe".into() }),
            (
                "report.pdf.scr",
                Risk::DoubleExtension {
                    shown: "pdf".into(),
                    real: "scr".into(),
                },
            ),
        ] {
            let dir = scratch("effective");
            let path = dir.join(name);
            let (tx, rx) = std::sync::mpsc::channel();
            let saved = save_checked(
                &path,
                b"x",
                move |r| {
                    tx.send(r).unwrap();
                    false
                },
                scan_clean,
                mark_ok,
            )
            .await
            .unwrap();
            assert!(!saved, "{name}");
            assert_eq!(rx.recv().unwrap(), expect, "{name}");
            assert!(!path.exists());
            std::fs::remove_dir(&dir).unwrap();
        }
    }

    #[tokio::test]
    async fn risky_name_with_accepted_confirmation_is_written_and_scanned() {
        let dir = scratch("accepted");
        let path = dir.join("tool.exe");
        assert!(
            save_checked(&path, b"MZ", |_| true, scan_clean, mark_ok)
                .await
                .unwrap()
        );
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[tokio::test]
    async fn safe_name_never_asks() {
        let dir = scratch("safe");
        let path = dir.join("notes.txt");
        let saved = save_checked(
            &path,
            b"hi",
            |_| panic!("must not ask"),
            scan_clean,
            mark_ok,
        )
        .await
        .unwrap();
        assert!(saved && path.exists());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn prompt_names_the_real_extension_in_both_languages() {
        let double = Risk::DoubleExtension {
            shown: "pdf".into(),
            real: "exe".into(),
        };
        let (title, body, ok, cancel) = risk_prompt(&double, Locale::Es419).unwrap();
        assert_eq!(title, "Este archivo puede ser peligroso");
        assert!(body.contains("Parece un .pdf pero en realidad es un .exe"));
        assert_eq!(
            (ok.as_str(), cancel.as_str()),
            ("Guardar igual", "Cancelar")
        );
        let (_, body, ok, cancel) =
            risk_prompt(&Risk::Dangerous { ext: "scr".into() }, Locale::En).unwrap();
        assert!(body.contains(".scr"));
        assert_eq!((ok.as_str(), cancel.as_str()), ("Save anyway", "Cancel"));
        let (_, exec_en, _, _) = risk_prompt(&Risk::Executable, Locale::En).unwrap();
        assert!(exec_en.contains("executable"));
        let (_, exec_es, _, _) = risk_prompt(&Risk::Executable, Locale::Es419).unwrap();
        assert!(exec_es.contains("ejecución"));
        assert!(risk_prompt(&Risk::Safe, Locale::En).is_none());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn saving_over_an_existing_executable_file_asks_for_confirmation() {
        use std::os::unix::fs::PermissionsExt;

        let dir = scratch("unix-exec-save");
        let path = dir.join("notes.txt");
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let saved = save_checked(
            &path,
            b"new",
            move |r| {
                tx.send(r).unwrap();
                false
            },
            scan_clean,
            mark_ok,
        )
        .await
        .unwrap();
        assert!(!saved);
        assert_eq!(rx.recv().unwrap(), Risk::Executable);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_refuses_amsi_threat_without_writing_to_disk() {
        let dir = scratch("amsi-blocked");
        let root = dir.join("open");
        let amsi_malware: AmsiScanner = |_, _| Ok(ScanOutcome::Blocked(BlockReason::Antivirus));
        let err = stage_and_scan_for_open(
            &root,
            "invoice.pdf",
            b"%PDF-threat",
            amsi_malware,
            scan_clean,
            mark_ok,
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some("antivirus"));
        assert!(!root.exists(), "blocked content must never touch disk");
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn open_refuses_amsi_admin_policy_without_writing_to_disk() {
        let dir = scratch("amsi-policy");
        let root = dir.join("open");
        let amsi_policy: AmsiScanner = |_, _| Ok(ScanOutcome::Blocked(BlockReason::Policy));
        let err = stage_and_scan_for_open(
            &root,
            "invoice.pdf",
            b"%PDF-policy",
            amsi_policy,
            scan_clean,
            mark_ok,
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
        assert_eq!(err.detail().as_deref(), Some("policy"));
        assert!(!root.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn open_refuses_dangerous_type_before_running_amsi() {
        let dir = scratch("amsi-dangerous");
        let root = dir.join("open");
        let amsi_panics: AmsiScanner = |_, _| panic!("AMSI should not run for refused file types");
        for bad in [
            "setup.exe",
            "invoice.pdf.exe",
            "invoice\u{202E}fdp.exe",
            "script.ps1. ",
        ] {
            let err = stage_and_scan_for_open(&root, bad, b"MZ", amsi_panics, scan_clean, mark_ok)
                .unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::BlockedAttachment);
            assert_eq!(
                err.detail().as_deref(),
                Some(crate::attachment_open::DANGEROUS_TYPE)
            );
            assert!(!root.exists(), "{bad} must not create open root");
        }
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn open_fallback_still_deletes_file_when_attachment_manager_blocks_or_cannot_verify() {
        let dir = scratch("amsi-fallback-enforce");
        let amsi_err: AmsiScanner = |_, _| Err("no AMSI provider".into());

        let root_av = dir.join("av");
        let err = stage_and_scan_for_open(
            &root_av,
            "report.pdf",
            b"%PDF-threat",
            amsi_err,
            scan_blocked,
            mark_ok,
        )
        .unwrap_err();
        assert_eq!(err.detail().as_deref(), Some("antivirus"));
        for entry in std::fs::read_dir(&root_av).unwrap() {
            assert_eq!(std::fs::read_dir(entry.unwrap().path()).unwrap().count(), 0);
        }

        let root_unverified = dir.join("unverified");
        let err = stage_and_scan_for_open(
            &root_unverified,
            "report.pdf",
            b"%PDF-unknown",
            amsi_err,
            scan_fails,
            mark_fails,
        )
        .unwrap_err();
        assert_eq!(err.detail().as_deref(), Some("unverified"));
        for entry in std::fs::read_dir(&root_unverified).unwrap() {
            assert_eq!(std::fs::read_dir(entry.unwrap().path()).unwrap().count(), 0);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_falls_back_to_attachment_manager_when_amsi_is_unavailable() {
        let dir = scratch("amsi-fallback");
        let amsi_err: AmsiScanner = |_, _| Err("no AMSI provider".into());
        let path = stage_and_scan_for_open(
            &dir,
            "report.pdf",
            b"%PDF-1.7",
            amsi_err,
            scan_clean,
            mark_ok,
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF-1.7");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inline_image_validation_rejects_empty_and_oversized_payloads() {
        let empty = validate_inline_image_bytes(&[]).unwrap_err();
        assert_eq!(empty.kind(), crate::error::ErrorKind::Invalid);
        assert_eq!(empty.detail().as_deref(), Some(invalid::IMAGE_UNREADABLE));

        assert!(validate_inline_image_bytes(&[0x89, b'P', b'N', b'G']).is_ok());

        let exact = vec![0u8; MAX_INLINE_IMAGE_BYTES];
        assert!(validate_inline_image_bytes(&exact).is_ok());

        let oversized = vec![0u8; MAX_INLINE_IMAGE_BYTES + 1];
        let err = validate_inline_image_bytes(&oversized).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Invalid);
        assert_eq!(err.detail().as_deref(), Some(invalid::IMAGE_TOO_BIG));
    }

    #[test]
    fn inline_image_name_sanitizes_paths_bidi_reserved_and_enforces_safe_extension() {
        assert_eq!(sanitize_inline_image_name(""), "image.png");
        assert_eq!(sanitize_inline_image_name("   "), "image.png");
        assert_eq!(sanitize_inline_image_name("..."), "image.png");
        assert_eq!(sanitize_inline_image_name("photo.JPG"), "photo.jpg");
        assert_eq!(sanitize_inline_image_name("banner.webp"), "banner.webp");
        assert_eq!(sanitize_inline_image_name("anim.gif"), "anim.gif");
        assert_eq!(sanitize_inline_image_name("chart"), "chart.png");
        assert_eq!(sanitize_inline_image_name("CON.png"), "_CON.png");
        assert_eq!(sanitize_inline_image_name("..CON.png"), "_CON.png");
        assert_eq!(
            sanitize_inline_image_name("invoice\u{202E}gnp.exe"),
            "invoicegnp.png"
        );
        assert_eq!(sanitize_inline_image_name("photo.png.exe"), "photo.png.png");
        for raw in ["../../etc/passwd", "..\\..\\evil.png", "../../evil.exe"] {
            let clean = sanitize_inline_image_name(raw);
            assert!(!clean.contains(['/', '\\']), "{clean}");
            assert!(!clean.starts_with('.'), "{clean}");
            assert!(clean.ends_with(".png"), "{clean}");
        }
        let long = format!("{}.webp", "a".repeat(300));
        let capped = sanitize_inline_image_name(&long);
        assert_eq!(capped.chars().count(), 200);
        assert!(capped.ends_with(".webp"));
    }
}

//! The address book (2.0 #229): contacts, groups, photos, recipient counts,
//! settings, vCard export and erase. Contacts are named by their Mindy id; no
//! command names a message, and no command sends mail. Photos are never sent
//! back in a list: `get_contact_photo` returns one on demand.

use std::collections::{BTreeMap, HashMap};

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::contacts::export;
use crate::contacts::import::{self, DuplicateAction, ImportPreview, ImportSummary, RowDecision};
use crate::contacts::import_session::ImportSessions;
use crate::contacts::model::{Contact, Frequency, Group, MAX_CONTACTS};
use crate::contacts::photo::PHOTO_INPUT_BYTES;
use crate::contacts::settings::{ContactSettings, SettingsStore};
use crate::contacts::store::{ContactStore, PhotoChange};
use crate::contacts::vcard::Version;
use crate::error::{AppError, AppResult};

/// The label of the contacts window: one at a time, so a second request focuses the first.
pub const CONTACTS_WINDOW: &str = "contacts";

/// The message for a picked file that cannot be read. The OS error text is left out: it can name the user's paths.
const FILE_NOT_OPENED: &str = "the file could not be opened";

/// Opens the contacts window (route `/contacts`), or focuses it when it is already open.
/// Returns its label.
#[tauri::command]
pub async fn open_contacts_window(app: AppHandle) -> AppResult<String> {
    if let Some(window) = app.get_webview_window(CONTACTS_WINDOW) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return Ok(CONTACTS_WINDOW.to_string());
    }
    let builder = tauri::WebviewWindowBuilder::new(
        &app,
        CONTACTS_WINDOW,
        tauri::WebviewUrl::App("/contacts".into()),
    )
    .title("Mindy")
    .transparent(true)
    .resizable(true)
    .inner_size(1040.0, 680.0)
    .min_inner_size(720.0, 480.0)
    .center()
    .visible(true)
    .on_navigation(|url| crate::shell::is_allowed_app_navigation(url));
    #[cfg(target_os = "macos")]
    let builder = builder
        .decorations(true)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);
    builder
        .build()
        .map_err(|e| AppError::Storage(e.to_string()))?;
    Ok(CONTACTS_WINDOW.to_string())
}

/// The whole book, without photo bytes. `hasPhoto` says which contacts have one.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct AddressBook {
    pub contacts: Vec<Contact>,
    pub groups: Vec<Group>,
    #[cfg_attr(test, ts(type = "Record<string, Frequency>"))]
    pub frequency: BTreeMap<String, Frequency>,
}

/// What `save_contact` does with the photo. Omitted means keep.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum PhotoInput {
    Keep,
    Remove,
    Upload {
        #[serde(rename = "dataBase64")]
        data_base64: String,
    },
}

/// The vCard versions the export writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub enum VcardVersion {
    #[serde(rename = "3.0")]
    V30,
    #[serde(rename = "4.0")]
    V40,
}

impl From<VcardVersion> for Version {
    fn from(version: VcardVersion) -> Self {
        match version {
            VcardVersion::V30 => Version::V30,
            VcardVersion::V40 => Version::V40,
        }
    }
}

/// The result of an export that was saved.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct VcardExported {
    pub written: u32,
}

#[tauri::command]
pub async fn load_address_book(book: State<'_, ContactStore>) -> AppResult<AddressBook> {
    let book = book.load()?;
    Ok(AddressBook {
        contacts: book.contacts,
        groups: book.groups,
        frequency: book.frequency,
    })
}

/// Adds or replaces a contact. The photo is checked before anything is written.
#[tauri::command]
pub async fn save_contact(
    book: State<'_, ContactStore>,
    contact: Contact,
    photo: Option<PhotoInput>,
) -> AppResult<Contact> {
    book.save_contact(contact, photo_change(photo)?)
}

#[tauri::command]
pub async fn delete_contacts(book: State<'_, ContactStore>, ids: Vec<String>) -> AppResult<()> {
    if ids.len() > MAX_CONTACTS {
        return Err(AppError::TooLarge("too many contacts".into()));
    }
    book.delete_contacts(&ids)
}

#[tauri::command]
pub async fn save_group(book: State<'_, ContactStore>, group: Group) -> AppResult<Group> {
    book.save_group(group)
}

#[tauri::command]
pub async fn delete_group(book: State<'_, ContactStore>, id: String) -> AppResult<()> {
    book.delete_group(&id)
}

/// Opens the image dialog in the backend (the webview never names a path) and
/// returns the picked file as base64, the form `save_contact` takes as an upload.
/// The size is checked before the file is read; `save_contact` decodes and
/// re-encodes it. `None` when the dialog is cancelled.
#[tauri::command]
pub async fn pick_contact_photo(app: AppHandle) -> AppResult<Option<String>> {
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
        .map_err(|_| AppError::Storage(FILE_NOT_OPENED.into()))?;
    tokio::task::spawn_blocking(move || -> AppResult<Option<String>> {
        let size = std::fs::metadata(&path)
            .map_err(|_| AppError::Storage(FILE_NOT_OPENED.into()))?
            .len();
        if size > PHOTO_INPUT_BYTES as u64 {
            return Err(AppError::TooLarge("the photo is over 2 MB".into()));
        }
        let bytes = std::fs::read(&path).map_err(|_| AppError::Storage(FILE_NOT_OPENED.into()))?;
        Ok(Some(
            base64::engine::general_purpose::STANDARD.encode(bytes),
        ))
    })
    .await
    .map_err(|_| AppError::Storage(FILE_NOT_OPENED.into()))?
}

/// The photo as a `data:` URI, for display only; `null` when there is none.
#[tauri::command]
pub async fn get_contact_photo(
    book: State<'_, ContactStore>,
    id: String,
) -> AppResult<Option<String>> {
    book.photo(&id)
}

/// Counts one sent message's addresses while counting is on. Not called by the
/// send path until the sending slice of #229 wires it in.
#[tauri::command]
pub async fn record_sent(
    book: State<'_, ContactStore>,
    store: State<'_, SettingsStore>,
    addresses: Vec<String>,
) -> AppResult<()> {
    count_sent(&book, &store, &addresses)
}

/// Counts only while the setting is on: switching it off stops counting.
fn count_sent(book: &ContactStore, store: &SettingsStore, addresses: &[String]) -> AppResult<()> {
    if !store.read()?.count_recipients {
        return Ok(());
    }
    book.record_sent(addresses)
}

#[tauri::command]
pub async fn get_contact_settings(store: State<'_, SettingsStore>) -> AppResult<ContactSettings> {
    store.read()
}

#[tauri::command]
pub async fn set_contact_settings(
    book: State<'_, ContactStore>,
    store: State<'_, SettingsStore>,
    settings: ContactSettings,
) -> AppResult<()> {
    apply_settings(&book, &store, settings)
}

/// Saves the settings. Switching the recipient count off clears the counts
/// first, so a failed clear leaves the setting as it was.
fn apply_settings(
    book: &ContactStore,
    store: &SettingsStore,
    next: ContactSettings,
) -> AppResult<()> {
    crate::contacts::settings::validate(&next)?;
    let before = store.read()?;
    if before.count_recipients && !next.count_recipients {
        book.clear_frequency()?;
    }
    store.update(|current| {
        *current = next;
        Ok(())
    })
}

/// Opens the save dialog in the backend (the webview never names a path), then
/// writes the text to the chosen file. `None` when the dialog is cancelled.
/// The file is plaintext by design: the user asked for it.
#[tauri::command]
pub async fn export_contacts(
    app: AppHandle,
    book: State<'_, ContactStore>,
    ids: Option<Vec<String>>,
    version: VcardVersion,
) -> AppResult<Option<VcardExported>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name("contacts.vcf")
        .add_filter("vCard", &["vcf"])
        .save_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| AppError::Invalid("the save location is not a file path".into()))?;
    let loaded = book.load()?;
    let (text, written) =
        export::vcard_text(&loaded, ids.as_deref(), version.into(), |id| book.photo(id))?;
    crate::store::write_atomic(&path, text.as_bytes())?;
    Ok(Some(VcardExported {
        written: u32::try_from(written).unwrap_or(u32::MAX),
    }))
}

/// Opens the file dialog in the backend (vCard or CSV; the webview never names a
/// file), reads and parses the file, and keeps its rows for [`commit_import`].
/// Returns the preview, or `None` when the dialog is cancelled. Nothing is
/// written to the book here.
#[tauri::command]
pub async fn start_import(
    app: AppHandle,
    book: State<'_, ContactStore>,
    sessions: State<'_, ImportSessions>,
) -> AppResult<Option<ImportPreview>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Contactos", &["vcf", "csv"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|_| AppError::Storage(FILE_NOT_OPENED.into()))?;
    let parsed = tokio::task::spawn_blocking(move || {
        let text = import::read_text(&path)?;
        import::parse_text(&text)
    })
    .await
    .map_err(|_| AppError::Storage("the import stopped unexpectedly".into()))??;
    // The preview's counts come from a copy of the book, so they match a commit with the default choice.
    let mut scratch = book.load()?;
    let applied = import::apply(&mut scratch, &parsed.rows, |_| DuplicateAction::Merge)?;
    let id = crate::contacts::model::new_id();
    let preview = import::preview(id.clone(), parsed.format, &parsed.rows, &applied);
    sessions.insert(id, parsed.rows);
    Ok(Some(preview))
}

/// Writes an open import: one locked book write (all or nothing), then its
/// photos. `default_action` applies to every duplicate; `overrides` changes single
/// rows. The session is closed on success and kept on failure, so a retry works.
#[tauri::command]
pub async fn commit_import(
    book: State<'_, ContactStore>,
    sessions: State<'_, ImportSessions>,
    import_id: String,
    default_action: DuplicateAction,
    overrides: Vec<RowDecision>,
) -> AppResult<ImportSummary> {
    let pending = sessions.take(&import_id)?;
    let decisions: HashMap<usize, DuplicateAction> = overrides
        .iter()
        .map(|decision| (decision.index as usize, decision.action))
        .collect();
    // The overrides are checked against the apply result inside the locked write: a refused one writes nothing.
    let written = book.apply_import(|store_book| {
        let applied = import::apply(store_book, &pending.rows, |row| {
            decisions.get(&row).copied().unwrap_or(default_action)
        })?;
        import::check_overrides(&pending.rows, &applied, &overrides)?;
        Ok(applied)
    });
    match written {
        Ok(applied) => {
            let photos_failed = book.store_photos(&applied.photos);
            Ok(import::summary(&pending.rows, &applied, photos_failed))
        }
        Err(error) => {
            sessions.restore(import_id, pending);
            Err(error)
        }
    }
}

/// Drops an open import without writing anything. An unknown id is ignored.
#[tauri::command]
pub async fn cancel_import(
    sessions: State<'_, ImportSessions>,
    import_id: String,
) -> AppResult<()> {
    sessions.cancel(&import_id);
    Ok(())
}

/// Deletes the book, every photo and the book key. Settings are kept (they
/// hold no personal data).
#[tauri::command]
pub async fn erase_contacts(book: State<'_, ContactStore>) -> AppResult<()> {
    book.erase_all()
}

/// The photo change of a save. Upload text is size-checked before decoding.
fn photo_change(photo: Option<PhotoInput>) -> AppResult<PhotoChange> {
    Ok(match photo {
        None | Some(PhotoInput::Keep) => PhotoChange::Keep,
        Some(PhotoInput::Remove) => PhotoChange::Remove,
        Some(PhotoInput::Upload { data_base64 }) => {
            PhotoChange::Replace(decode_photo(&data_base64)?)
        }
    })
}

fn decode_photo(data_base64: &str) -> AppResult<Vec<u8>> {
    if data_base64.len() > PHOTO_INPUT_BYTES.div_ceil(3) * 4 {
        return Err(AppError::TooLarge("the photo is too large".into()));
    }
    base64::engine::general_purpose::STANDARD
        .decode(data_base64)
        .map_err(|_| AppError::Invalid("the photo is not valid base64".into()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chrono::Utc;

    use super::*;
    use crate::contacts::model::{self, ContactSource, LabeledValue};
    use crate::error::ErrorKind;
    use crate::keychain::MemoryStore;
    use crate::test_support::TempDir;

    fn person(email: &str) -> Contact {
        Contact {
            id: String::new(),
            uid: String::new(),
            display_name: email.into(),
            given: None,
            family: None,
            emails: vec![LabeledValue {
                label: "work".into(),
                value: email.into(),
            }],
            phones: Vec::new(),
            org: None,
            title: None,
            notes: None,
            has_photo: false,
            groups: Vec::new(),
            source: ContactSource::Local,
            etag: None,
            read_only: false,
            favorite: false,
            nickname: None,
            birthday: None,
            anniversary: None,
            department: None,
            addresses: Vec::new(),
            websites: Vec::new(),
            handles: Vec::new(),
            related: Vec::new(),
            updated: Utc::now(),
        }
    }

    fn book_in(dir: &TempDir) -> ContactStore {
        ContactStore::new(&dir.0, Arc::new(MemoryStore::default()))
    }

    #[test]
    fn a_missing_photo_or_keep_keeps_the_stored_photo() {
        assert!(matches!(photo_change(None).unwrap(), PhotoChange::Keep));
        assert!(matches!(
            photo_change(Some(PhotoInput::Keep)).unwrap(),
            PhotoChange::Keep
        ));
        assert!(matches!(
            photo_change(Some(PhotoInput::Remove)).unwrap(),
            PhotoChange::Remove
        ));
    }

    #[test]
    fn an_upload_is_decoded_and_bad_text_is_refused() {
        let upload = |text: &str| PhotoInput::Upload {
            data_base64: text.into(),
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"image");
        match photo_change(Some(upload(&encoded))).unwrap() {
            PhotoChange::Replace(bytes) => assert_eq!(bytes, b"image"),
            _ => panic!("an upload replaces the photo"),
        }
        let Err(err) = photo_change(Some(upload("!!! not base64"))) else {
            panic!("expected a refusal");
        };
        assert_eq!(err.kind(), ErrorKind::Invalid);
    }

    #[test]
    fn an_upload_longer_than_the_input_limit_is_refused_before_decoding() {
        let too_long = "A".repeat(PHOTO_INPUT_BYTES.div_ceil(3) * 4 + 4);
        let err = decode_photo(&too_long).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::TooLarge);
    }

    #[test]
    fn switching_counting_off_clears_the_counts_and_keeps_the_book() {
        let dir = TempDir::new();
        let book = book_in(&dir);
        let settings = crate::contacts::settings::store(&dir.0);
        book.save_contact(person("ana@example.com"), PhotoChange::Keep)
            .unwrap();
        book.record_sent(&["ana@example.com".to_string()]).unwrap();

        apply_settings(
            &book,
            &settings,
            ContactSettings {
                add_on_reply: true,
                count_recipients: false,
                default_country: "AR".into(),
            },
        )
        .unwrap();

        let loaded = book.load().unwrap();
        assert!(loaded.frequency.is_empty());
        assert_eq!(loaded.contacts.len(), 1);
        let saved = settings.read().unwrap();
        assert!(saved.add_on_reply);
        assert!(!saved.count_recipients);
    }

    #[test]
    fn counting_stops_while_the_setting_is_off() {
        let dir = TempDir::new();
        let book = book_in(&dir);
        let settings = crate::contacts::settings::store(&dir.0);
        count_sent(&book, &settings, &["ana@example.com".to_string()]).unwrap();
        assert_eq!(book.load().unwrap().frequency.len(), 1);
        settings
            .update(|current| {
                current.count_recipients = false;
                Ok(())
            })
            .unwrap();
        count_sent(&book, &settings, &["bo@example.com".to_string()]).unwrap();
        let counts = book.load().unwrap().frequency;
        assert_eq!(counts.len(), 1);
        assert!(counts.contains_key("ana@example.com"));
    }

    #[test]
    fn a_refused_clear_leaves_the_setting_as_it_was() {
        let dir = TempDir::new();
        let book = book_in(&dir);
        let settings = crate::contacts::settings::store(&dir.0);
        std::fs::write(dir.0.join("contacts-settings.json"), b"{}").unwrap();
        // An unreadable book: the clear is refused, so the setting must not change.
        std::fs::create_dir_all(dir.0.join("contacts")).unwrap();
        std::fs::write(dir.0.join("contacts").join("book.bin"), b"garbage").unwrap();
        let before = settings.read().unwrap();
        let next = ContactSettings {
            add_on_reply: before.add_on_reply,
            count_recipients: false,
            default_country: before.default_country.clone(),
        };
        assert!(apply_settings(&book, &settings, next).is_err());
        assert!(settings.read().unwrap().count_recipients);
    }

    #[test]
    fn the_export_version_maps_to_the_writer_version() {
        assert_eq!(Version::from(VcardVersion::V30), Version::V30);
        assert_eq!(Version::from(VcardVersion::V40), Version::V40);
    }

    #[test]
    fn a_valid_id_names_a_contact_and_an_invalid_one_is_refused() {
        let dir = TempDir::new();
        let book = book_in(&dir);
        let saved = book
            .save_contact(person("ana@example.com"), PhotoChange::Keep)
            .unwrap();
        assert!(model::valid_id(&saved.id));
        assert!(book.photo("../escape").is_err());
        assert_eq!(book.photo(&saved.id).unwrap(), None);
    }
}

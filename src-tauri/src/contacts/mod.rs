//! The local address book (2.0 #229): contacts, groups and recipient frequency
//! in one sealed file, one sealed file per photo, the vCard reader and writer,
//! the export, and the settings. The commands are in `commands/contacts.rs`.

pub mod csv;
pub mod decode;
pub mod export;
pub mod import;
pub mod import_session;
pub mod model;
pub mod photo;
pub mod settings;
pub mod store;
pub mod vcard;

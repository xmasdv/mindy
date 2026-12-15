//! The local address book (2.0 #229): contacts, groups and recipient
//! frequency in one sealed file, one sealed file per photo, and the vCard
//! reader and writer. No IPC yet; that follows in a later slice.

pub mod model;
pub mod photo;
pub mod store;
pub mod vcard;

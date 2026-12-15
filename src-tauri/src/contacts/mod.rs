//! The local address book (2.0 #229): contacts, groups and recipient
//! frequency in one sealed file, one sealed file per photo. Storage only; the
//! vCard format and the IPC follow in later slices.

pub mod model;
pub mod photo;
pub mod store;

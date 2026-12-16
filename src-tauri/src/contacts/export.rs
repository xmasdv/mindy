//! The vCard export (2.0 #229): the chosen contacts with their photos and group
//! names, as one vCard text. Pure: the caller picks the file and writes it.

use std::collections::HashSet;

use super::model::{BookFile, Contact, MAX_CONTACTS};
use super::vcard::{self, Version, WriteCard};
use crate::error::{AppError, AppResult};

/// The vCard text and the number of contacts in it.
///
/// `ids` picks contacts (unknown ids are ignored, book order is kept); `None`
/// exports the whole book. `photo_of` gives the `data:` URI of a photo and is
/// asked only for contacts that have one.
pub fn vcard_text(
    book: &BookFile,
    ids: Option<&[String]>,
    version: Version,
    photo_of: impl Fn(&str) -> AppResult<Option<String>>,
) -> AppResult<(String, usize)> {
    if ids.is_some_and(|ids| ids.len() > MAX_CONTACTS) {
        return Err(AppError::TooLarge("too many contacts to export".into()));
    }
    let wanted: Option<HashSet<&str>> = ids.map(|ids| ids.iter().map(String::as_str).collect());
    let chosen: Vec<&Contact> = book
        .contacts
        .iter()
        .filter(|c| wanted.as_ref().is_none_or(|w| w.contains(c.id.as_str())))
        .collect();
    if chosen.is_empty() {
        return Err(AppError::Invalid("no contact to export".into()));
    }
    let photos = chosen
        .iter()
        .map(|c| {
            if c.has_photo {
                photo_of(&c.id)
            } else {
                Ok(None)
            }
        })
        .collect::<AppResult<Vec<_>>>()?;
    let categories: Vec<Vec<String>> = chosen.iter().map(|c| group_names(book, c)).collect();
    let cards: Vec<WriteCard<'_>> = chosen
        .iter()
        .zip(photos.iter())
        .zip(categories.iter())
        .map(|((&contact, photo), categories)| WriteCard {
            contact,
            photo: photo.as_deref(),
            categories: categories.as_slice(),
        })
        .collect();
    Ok((vcard::write(&cards, version), chosen.len()))
}

/// The names of the groups a contact belongs to, in group order.
fn group_names(book: &BookFile, contact: &Contact) -> Vec<String> {
    book.groups
        .iter()
        .filter(|g| contact.groups.contains(&g.id))
        .map(|g| g.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use chrono::Utc;

    use super::*;
    use crate::contacts::model::{ContactSource, Group, LabeledValue};

    fn contact(id: &str, name: &str, has_photo: bool) -> Contact {
        Contact {
            id: id.into(),
            uid: format!("uid-{id}"),
            display_name: name.into(),
            given: None,
            family: None,
            emails: vec![LabeledValue {
                label: "work".into(),
                value: format!("{}@example.com", name.to_lowercase()),
            }],
            phones: Vec::new(),
            org: None,
            title: None,
            notes: None,
            has_photo,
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

    fn book() -> BookFile {
        let mut ana = contact("a", "Ana", true);
        ana.groups = vec!["g1".into()];
        let bo = contact("b", "Bo", false);
        BookFile {
            contacts: vec![ana, bo],
            groups: vec![Group {
                id: "g1".into(),
                name: "Team".into(),
                members: vec!["a".into()],
            }],
            ..BookFile::default()
        }
    }

    fn photo(_: &str) -> AppResult<Option<String>> {
        Ok(Some("data:image/jpeg;base64,AAAA".into()))
    }

    #[test]
    fn exports_the_book_in_order_with_group_names() {
        let no_photo = |_: &str| Ok(None);
        let (text, written) = vcard_text(&book(), None, Version::V40, no_photo).unwrap();
        assert_eq!(written, 2);
        let parsed = vcard::parse(&text).unwrap();
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let names: Vec<&str> = parsed
            .candidates
            .iter()
            .map(|c| c.contact.display_name.as_str())
            .collect();
        assert_eq!(names, ["Ana", "Bo"]);
        assert_eq!(parsed.candidates[0].categories, ["Team"]);
    }

    #[test]
    fn only_a_contact_with_a_photo_carries_one_in_the_text() {
        let (text, _) = vcard_text(&book(), None, Version::V40, photo).unwrap();
        assert_eq!(text.matches("PHOTO:data:image/jpeg;base64,").count(), 1);
    }

    #[test]
    fn an_id_filter_keeps_book_order_and_ignores_unknown_ids() {
        let ids = ["b".to_string(), "ghost".to_string(), "a".to_string()];
        let (text, written) = vcard_text(&book(), Some(&ids), Version::V30, photo).unwrap();
        assert_eq!(written, 2);
        let parsed = vcard::parse(&text).unwrap();
        assert_eq!(parsed.candidates[0].contact.display_name, "Ana");
    }

    #[test]
    fn a_selection_with_no_known_contact_is_refused() {
        let ids = ["ghost".to_string()];
        assert!(vcard_text(&book(), Some(&ids), Version::V40, photo).is_err());
        assert!(vcard_text(&BookFile::default(), None, Version::V40, photo).is_err());
    }

    #[test]
    fn photos_are_asked_only_for_contacts_that_have_one() {
        let asked = Cell::new(0);
        let counting = |id: &str| {
            asked.set(asked.get() + 1);
            assert_eq!(id, "a");
            Ok(Some("data:image/jpeg;base64,AAAA".into()))
        };
        vcard_text(&book(), None, Version::V40, counting).unwrap();
        assert_eq!(asked.get(), 1);
    }
}

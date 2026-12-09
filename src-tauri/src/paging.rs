//! Newest-first paging over IMAP sequence numbers.

/// Returns the IMAP sequence set (`start:end`) for a newest-first page, or
/// `None` when the page is past the end of the mailbox.
///
/// `exists` is the mailbox message count, `page` is zero-based, and the
/// newest message has the highest sequence number.
pub fn page_sequence(exists: u32, page: u32, page_size: u32) -> Option<String> {
    if page_size == 0 {
        return None;
    }
    let skipped = page.checked_mul(page_size)?;
    if skipped >= exists {
        return None;
    }
    let end = exists - skipped;
    let start = end.saturating_sub(page_size - 1).max(1);
    Some(format!("{start}:{end}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_page_holds_the_newest_messages() {
        assert_eq!(page_sequence(120, 0, 50).as_deref(), Some("71:120"));
    }

    #[test]
    fn last_partial_page_stops_at_one() {
        assert_eq!(page_sequence(120, 2, 50).as_deref(), Some("1:20"));
    }

    #[test]
    fn page_past_the_end_is_none() {
        assert_eq!(page_sequence(120, 3, 50), None);
        assert_eq!(page_sequence(0, 0, 50), None);
    }

    #[test]
    fn zero_page_size_is_none() {
        assert_eq!(page_sequence(10, 0, 0), None);
    }

    #[test]
    fn small_mailbox_fits_one_page() {
        assert_eq!(page_sequence(3, 0, 50).as_deref(), Some("1:3"));
    }
}

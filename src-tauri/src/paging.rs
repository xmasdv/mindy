//! Newest-first paging over IMAP sequence numbers.

/// Returns the IMAP sequence set (`start:end`) for the `count` newest-first
/// messages after skipping the `skip` newest ones, or `None` when nothing is
/// left. Unlike [`page_sequence`], the offset need not be a page multiple.
pub fn offset_sequence(exists: u32, skip: u32, count: u32) -> Option<String> {
    if count == 0 || skip >= exists {
        return None;
    }
    let end = exists - skip;
    let start = end.saturating_sub(count - 1).max(1);
    Some(format!("{start}:{end}"))
}

/// Returns the IMAP sequence set (`start:end`) for a newest-first page, or
/// `None` when the page is past the end of the mailbox.
///
/// `exists` is the mailbox message count, `page` is zero-based, and the
/// newest message has the highest sequence number.
pub fn page_sequence(exists: u32, page: u32, page_size: u32) -> Option<String> {
    offset_sequence(exists, page.checked_mul(page_size)?, page_size)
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
    fn offset_sequence_skips_any_number_of_newest_messages() {
        assert_eq!(offset_sequence(120, 0, 50).as_deref(), Some("71:120"));
        assert_eq!(offset_sequence(120, 30, 50).as_deref(), Some("41:90"));
        assert_eq!(offset_sequence(120, 110, 50).as_deref(), Some("1:10"));
        assert_eq!(offset_sequence(120, 120, 50), None);
        assert_eq!(offset_sequence(120, 0, 0), None);
        assert_eq!(offset_sequence(120, u32::MAX, 50), None);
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

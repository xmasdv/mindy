//! Server capabilities, and the keywords one selected mailbox accepts. The
//! capabilities are a property of the connection (RFC 3501 6.2.1 allows them to
//! change after LOGIN, so they are read after authentication). Keyword support
//! belongs to the mailbox: it comes from that SELECT or EXAMINE's PERMANENTFLAGS.

use async_imap::Session;
use async_imap::types::Flag;

use super::Stream;
use crate::error::AppResult;

/// The extensions Mindy checks for. Each field is what the server answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// MOVE (RFC 6851).
    pub move_cmd: bool,
    /// UIDPLUS (RFC 4315): COPYUID, APPENDUID and UID EXPUNGE.
    pub uidplus: bool,
    /// CONDSTORE (RFC 7162): MODSEQ and UNCHANGEDSINCE.
    pub condstore: bool,
    /// QRESYNC (RFC 7162).
    pub qresync: bool,
    /// IDLE (RFC 2177).
    pub idle: bool,
    /// SPECIAL-USE (RFC 6154).
    pub special_use: bool,
    /// SORT (RFC 5256).
    pub sort: bool,
    /// THREAD=REFERENCES (RFC 5256).
    pub thread_references: bool,
    /// ESEARCH (RFC 4731).
    pub esearch: bool,
    /// LIST-EXTENDED (RFC 5258): LIST can return the SPECIAL-USE attributes.
    pub list_extended: bool,
    /// X-GM-EXT-1 (Gmail: THRID, LABELS, RAW).
    pub gmail_ext: bool,
}

impl Capabilities {
    /// Reads the flags out of a parsed CAPABILITY answer. Unknown atoms are ignored.
    pub fn from_raw(raw: &async_imap::types::Capabilities) -> Self {
        Self {
            move_cmd: raw.has_str("MOVE"),
            uidplus: raw.has_str("UIDPLUS"),
            condstore: raw.has_str("CONDSTORE"),
            qresync: raw.has_str("QRESYNC"),
            idle: raw.has_str("IDLE"),
            special_use: raw.has_str("SPECIAL-USE"),
            sort: raw.has_str("SORT"),
            thread_references: raw.has_str("THREAD=REFERENCES"),
            esearch: raw.has_str("ESEARCH"),
            list_extended: raw.has_str("LIST-EXTENDED"),
            gmail_ext: raw.has_str("X-GM-EXT-1"),
        }
    }
}

/// Asks the server for its capabilities: one CAPABILITY command.
pub async fn read_capabilities<S: Stream>(session: &mut Session<S>) -> AppResult<Capabilities> {
    let raw = session.capabilities().await?;
    Ok(Capabilities::from_raw(&raw))
}

/// The keywords one selected mailbox accepts, from its PERMANENTFLAGS. `\*`
/// means a client may create any keyword; otherwise only the listed ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeywordSupport {
    any_new: bool,
    listed: Vec<String>,
}

impl KeywordSupport {
    pub fn from_permanent_flags(permanent: &[Flag<'_>]) -> Self {
        Self {
            any_new: permanent.iter().any(|f| matches!(f, Flag::MayCreate)),
            listed: permanent
                .iter()
                .filter_map(|f| match f {
                    Flag::Custom(name) => Some(name.to_string()),
                    _ => None,
                })
                .collect(),
        }
    }

    /// Whether `keyword` may be stored in the mailbox (names compare case-insensitively).
    pub fn allows(&self, keyword: &str) -> bool {
        self.any_new || self.listed.iter().any(|l| l.eq_ignore_ascii_case(keyword))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_imap::Script;

    /// Reads the capabilities of a server advertising `caps`, and the commands it received.
    async fn read_from_server(caps: &'static str) -> (AppResult<Capabilities>, Vec<String>) {
        Script::new()
            .caps(caps)
            .run(|mut session| async move {
                let result = read_capabilities(&mut session).await;
                (result, session)
            })
            .await
    }

    /// Sets the one field an atom should turn on.
    type SetFlag = fn(&mut Capabilities);

    #[tokio::test]
    async fn capabilities_parse_each_flag() {
        // Each atom sets exactly one field.
        let cases: [(&str, SetFlag); 10] = [
            ("MOVE", |c: &mut Capabilities| c.move_cmd = true),
            ("UIDPLUS", |c: &mut Capabilities| c.uidplus = true),
            ("CONDSTORE", |c: &mut Capabilities| c.condstore = true),
            ("QRESYNC", |c: &mut Capabilities| c.qresync = true),
            ("IDLE", |c: &mut Capabilities| c.idle = true),
            ("SPECIAL-USE", |c: &mut Capabilities| c.special_use = true),
            ("SORT", |c: &mut Capabilities| c.sort = true),
            ("THREAD=REFERENCES", |c: &mut Capabilities| {
                c.thread_references = true
            }),
            ("ESEARCH", |c: &mut Capabilities| c.esearch = true),
            ("X-GM-EXT-1", |c: &mut Capabilities| c.gmail_ext = true),
        ];
        for (atom, set) in cases {
            let mut expected = Capabilities::default();
            set(&mut expected);
            let (result, _) = read_from_server(atom).await;
            assert_eq!(result.unwrap(), expected, "{atom}");
        }
        // Unknown atoms and the base IMAP4rev1 set nothing.
        let (result, _) = read_from_server("IMAP4rev1 LITERAL+ XYZZY").await;
        assert_eq!(result.unwrap(), Capabilities::default());
    }

    #[tokio::test]
    async fn list_extended_is_read_for_special_use_listing() {
        let (result, _) = read_from_server("LIST-EXTENDED").await;
        assert!(result.unwrap().list_extended);
    }

    #[tokio::test]
    async fn capability_is_requested_once_per_connection() {
        let (result, commands) = read_from_server("MOVE").await;
        assert!(result.unwrap().move_cmd);
        assert_eq!(
            commands
                .iter()
                .filter(|c| c.as_str() == "CAPABILITY")
                .count(),
            1
        );
    }

    #[test]
    fn keyword_support_from_permanentflags() {
        let wildcard = KeywordSupport::from_permanent_flags(&[Flag::Seen, Flag::MayCreate]);
        assert!(wildcard.allows("$Junk"));
        assert!(wildcard.allows("Project-X"));

        let listed =
            KeywordSupport::from_permanent_flags(&[Flag::Seen, Flag::Custom("$junk".into())]);
        assert!(
            listed.allows("$Junk"),
            "keyword names compare case-insensitively"
        );
        assert!(!listed.allows("$NotJunk"));

        let none = KeywordSupport::from_permanent_flags(&[Flag::Seen, Flag::Flagged]);
        assert!(!none.allows("$Junk"));
        assert_eq!(
            KeywordSupport::from_permanent_flags(&[]),
            KeywordSupport::default()
        );
    }
}

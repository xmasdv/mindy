use super::connect::greeting_follows_handshake;
use super::listing::Verdict;
use super::preview_fetch::{attach_attachments, attach_previews, part_node, unless_refused};
use super::search::keep_newest;
use super::*;

use crate::error::{AppError, AppResult, Capability, invalid};
use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{Folder, MessageFlag, MessageSummary, Security, SpecialFolders, SpecialRole};
use async_imap::Session;
use std::cmp::Reverse;

use crate::test_support::fake_imap::{Action, Script as ImapScript};
use crate::test_support::fixtures as test_support;

#[cfg(test)]
mod core_tests {
    use async_imap::imap_proto::{
        BodyContentCommon, BodyContentSinglePart, BodyStructure, ContentDisposition,
        ContentEncoding, ContentType,
    };
    use std::borrow::Cow;

    fn common(
        ty: &'static str,
        subtype: &'static str,
        attachment: bool,
    ) -> BodyContentCommon<'static> {
        BodyContentCommon {
            ty: ContentType {
                ty: Cow::Borrowed(ty),
                subtype: Cow::Borrowed(subtype),
                params: None,
            },
            disposition: attachment.then_some(ContentDisposition {
                ty: Cow::Borrowed("attachment"),
                params: None,
            }),
            language: None,
            location: None,
        }
    }

    fn text(subtype: &'static str) -> BodyStructure<'static> {
        BodyStructure::Text {
            common: common("TEXT", subtype, false),
            other: BodyContentSinglePart {
                id: None,
                md5: None,
                description: None,
                transfer_encoding: ContentEncoding::SevenBit,
                octets: 100,
            },
            lines: 3,
            extension: None,
        }
    }

    fn multipart(
        subtype: &'static str,
        attachment: bool,
        bodies: Vec<BodyStructure<'static>>,
    ) -> BodyStructure<'static> {
        BodyStructure::Multipart {
            common: common("MULTIPART", subtype, attachment),
            bodies,
            extension: None,
        }
    }

    fn sections(bs: &BodyStructure<'_>) -> Vec<String> {
        crate::preview::candidates(&super::part_node(bs))
            .iter()
            .map(|c| c.section_string())
            .collect()
    }

    #[test]
    fn attached_multipart_text_is_never_a_preview_candidate() {
        let mixed = multipart(
            "MIXED",
            false,
            vec![
                text("HTML"),
                multipart("ALTERNATIVE", true, vec![text("PLAIN"), text("HTML")]),
            ],
        );
        assert_eq!(sections(&mixed), vec!["1"]);
        let only_attached = multipart(
            "MIXED",
            false,
            vec![multipart("ALTERNATIVE", true, vec![text("PLAIN")])],
        );
        assert!(sections(&only_attached).is_empty());
        // The same layout without the attachment disposition is inline text.
        let inline = multipart(
            "MIXED",
            false,
            vec![multipart(
                "ALTERNATIVE",
                false,
                vec![text("PLAIN"), text("HTML")],
            )],
        );
        assert_eq!(sections(&inline), vec!["1.1", "1.2"]);
    }

    use super::test_support::{at_in, fref};
    use super::*;
    use crate::error::ErrorKind;

    fn at(uid: u32) -> MessageRef {
        at_in("INBOX", uid)
    }

    #[test]
    fn a_native_move_plan_never_includes_copy_store_or_expunge() {
        let plan = native_move_plan(true).unwrap();
        assert_eq!(plan, ["SELECT", "UID MOVE"]);
        for verb in plan {
            assert!(
                !["COPY", "STORE", "EXPUNGE"]
                    .iter()
                    .any(|bad| verb.contains(bad)),
                "{verb}"
            );
        }
        assert!(
            native_move_plan(false).is_err(),
            "no MOVE: no plan at all, so not even UIDPLUS is used"
        );
    }

    #[test]
    fn a_notification_delete_is_refused_without_native_move() {
        assert!(require_native_move(true).is_ok());
        assert!(matches!(
            require_native_move(false),
            Err(AppError::Unsupported(Capability::Move))
        ));
    }

    #[test]
    fn keep_newest_holds_only_the_largest_uids_while_streaming() {
        let mut heap = std::collections::BinaryHeap::new();
        for uid in [5, 1, 9, 3, 7, 2, 8] {
            keep_newest(&mut heap, 3, uid);
            assert!(heap.len() <= 3, "never more than the limit");
        }
        let mut kept: Vec<u32> = heap.into_iter().map(|Reverse(u)| u).collect();
        kept.sort_unstable();
        assert_eq!(kept, [7, 8, 9]);
        let mut none = std::collections::BinaryHeap::new();
        keep_newest(&mut none, 0, 4);
        assert!(none.is_empty());
    }

    async fn folder_transcript(
        caps: &str,
        list_status: &str,
        mutation: crate::folder_management::Mutation<'_>,
    ) -> (AppResult<()>, Vec<String>) {
        folder_transcript_with(
            caps,
            list_status,
            mutation,
            &crate::model::SpecialFolders::default(),
        )
        .await
    }

    pub(super) async fn folder_transcript_with(
        caps: &str,
        list_status: &str,
        mutation: crate::folder_management::Mutation<'_>,
        mapping: &crate::model::SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        ImapScript::new()
            .caps(caps)
            .list("* LIST (\\HasChildren) \"/\" \"Work\"\r\n* LIST (\\HasNoChildren) \"/\" \"Work/Notes\"\r\n* LIST (\\Sent \\HasNoChildren) \"/\" \"Special\"\r\n")
            .list_status(list_status)
            .run_connected(|mut session, caps| async move {
                let result = mutate_folder(&mut session, &caps, mutation, mapping).await;
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn folder_roles_use_parsed_list_and_request_special_use() {
        use crate::folder_management::Mutation;
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "OK", Mutation::Rename("Work", "Projects")).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "RENAME \"Work\" \"Projects\""
            ]
        );
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "OK", Mutation::Delete("Special")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
    }

    #[tokio::test]
    async fn folder_refuses_untrusted_roles_but_allows_create() {
        use crate::folder_management::Mutation;
        let (result, commands) = folder_transcript("", "OK", Mutation::Delete("Work")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY"]);
        let (result, commands) =
            folder_transcript("SPECIAL-USE", "NO", Mutation::Rename("Work", "Other")).await;
        assert!(result.is_err());
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        let (result, commands) = folder_transcript("", "OK", Mutation::Create("New")).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" *", "CREATE \"New\""]);
    }

    // The server records every command until the client closes the duplex stream.
    async fn move_transcript(capabilities: &str, fail_store: bool) -> (AppResult<()>, Vec<String>) {
        ImapScript::new()
            .caps(capabilities)
            .exists(3)
            .validity(7)
            .refuse(if fail_store { "UID STORE " } else { "" })
            .run_connected(|mut session, caps| async move {
                let result = move_messages(
                    &mut session,
                    &caps,
                    &fref("INBOX", 7),
                    &[7, 9],
                    "Archive",
                    MovePolicy::Any,
                )
                .await
                .map(|_| ())
                .map_err(AppError::from);
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn move_uses_uid_move_when_available() {
        let (result, commands) = move_transcript("MOVE UIDPLUS", false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 7,9 \"Archive\""]
        );
    }

    #[tokio::test]
    async fn move_uidplus_fallback_targets_only_selected_uids() {
        let (result, commands) = move_transcript("UIDPLUS", false).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID COPY 7,9 \"Archive\"",
                "UID STORE 7,9 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 7,9"
            ]
        );
    }

    #[tokio::test]
    async fn move_without_capabilities_refuses_before_select_or_copy() {
        let (result, commands) = move_transcript("", false).await;
        assert!(
            matches!(
                result,
                Err(AppError::Unsupported(Capability::MoveOrUidplus))
            ),
            "{result:?}"
        );
        assert_eq!(commands, ["CAPABILITY"]);
    }

    #[tokio::test]
    async fn move_copy_then_store_failure_does_not_replay_or_expunge() {
        let (result, commands) = move_transcript("UIDPLUS", true).await;
        assert!(result.is_err());
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "SELECT \"INBOX\"",
                "UID COPY 7,9 \"Archive\"",
                "UID STORE 7,9 +FLAGS.SILENT (\\Deleted)"
            ]
        );
    }

    // A server whose SELECT reports `validity`; records every command.
    async fn checked_move_transcript(validity: u32, expected: u32) -> (AppResult<()>, Vec<String>) {
        ImapScript::new()
            .caps("MOVE UIDPLUS")
            .exists(3)
            .validity(validity)
            .run_connected(|mut session, caps| async move {
                let result = move_messages(
                    &mut session,
                    &caps,
                    &fref("INBOX", expected),
                    &[7],
                    "Archive",
                    MovePolicy::Any,
                )
                .await
                .map(|_| ())
                .map_err(AppError::from);
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn move_refuses_a_changed_uidvalidity_before_any_move_or_copy() {
        let (result, commands) = checked_move_transcript(8, 7).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["CAPABILITY", "SELECT \"INBOX\""]);
    }

    #[tokio::test]
    async fn move_with_the_matching_uidvalidity_proceeds() {
        let (result, commands) = checked_move_transcript(7, 7).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["CAPABILITY", "SELECT \"INBOX\"", "UID MOVE 7 \"Archive\""]
        );
    }

    #[test]
    fn a_changed_uidvalidity_refuses_the_request() {
        assert!(validity_matches(7, Some(7)).is_ok());
        assert_eq!(
            validity_matches(7, Some(8)).unwrap_err().kind(),
            ErrorKind::StaleFolder
        );
        assert_eq!(
            validity_matches(7, None).unwrap_err().kind(),
            ErrorKind::StaleFolder
        );
    }

    #[test]
    fn decodes_encoded_words() {
        assert_eq!(decode_header_value(b"=?UTF-8?B?Q2Fmw6k=?="), "Café");
        assert_eq!(decode_header_value(b"=?ISO-8859-1?Q?Se=F1or?="), "Señor");
    }

    #[test]
    fn plain_header_values_pass_through() {
        assert_eq!(decode_header_value(b"Weekly report"), "Weekly report");
        assert_eq!(decode_header_value(b""), "");
    }

    #[test]
    fn quote_escapes_quotes_and_backslashes() {
        assert_eq!(quote("hello"), "\"hello\"");
        assert_eq!(quote(r#"say "hi" \ bye"#), r#""say \"hi\" \\ bye""#);
    }

    #[test]
    fn quote_strips_line_breaks() {
        assert_eq!(quote("a\r\nb"), "\"a  b\"");
    }

    const SIMPLE: &[u8] = b"From: Ana <ana@example.com>\r\nTo: bob@example.com\r\nSubject: =?UTF-8?B?SG9sYQ==?=\r\nMessage-ID: <m1@example.com>\r\nDate: Tue, 1 Jul 2025 10:00:00 +0000\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nLine one\r\n<b>not html</b>\r\n";

    #[test]
    fn parses_plain_text_message_safely() {
        let m = parse_message(SIMPLE, &at(7), false, &[], false).unwrap();
        assert_eq!(m.subject, "Hola");
        assert_eq!(m.from[0].email, "ana@example.com");
        assert_eq!(m.from[0].name.as_deref(), Some("Ana"));
        assert_eq!(m.message_id.as_deref(), Some("m1@example.com"));
        assert!(m.text.contains("Line one"));
        assert!(m.html.contains("&lt;b&gt;not html&lt;/b&gt;"));
        assert_eq!(m.message.uid, 7);
    }

    const HTML_WITH_CID: &[u8] = b"From: a@example.com\r\nSubject: pic\r\nContent-Type: multipart/related; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"cid:logo1\"><img src=\"https://track.example/x.gif\"><script>bad()</script>\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <logo1>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b--\r\n";

    #[test]
    fn inlines_cid_images_and_sanitizes_html() {
        let m = parse_message(HTML_WITH_CID, &at(1), false, &[], false).unwrap();
        assert!(m.html.contains("data:image/png;base64,"));
        assert!(!m.html.contains("track.example"));
        assert!(!m.html.contains("bad()"));
        assert!(m.attachments.is_empty());
    }

    const REMOTE_IMG: &[u8] = b"From: Ana <Ana@Example.com>\r\nSubject: promo\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"https://img.example/p.png\">\r\n";

    #[test]
    fn remote_images_are_blocked_until_allowed_or_trusted() {
        use crate::model::RemoteImages;
        let blocked = parse_message(REMOTE_IMG, &at(1), false, &[], false).unwrap();
        assert_eq!(blocked.remote_images, RemoteImages::Blocked);
        assert!(!blocked.html.contains("img.example"));
        let shown = parse_message(REMOTE_IMG, &at(1), true, &[], false).unwrap();
        assert_eq!(shown.remote_images, RemoteImages::Shown);
        assert!(shown.html.contains("https://img.example/p.png"));
        let trusted = parse_message(
            REMOTE_IMG,
            &at(1),
            false,
            &["ana@example.com".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(trusted.remote_images, RemoteImages::Shown);
        let other = parse_message(
            REMOTE_IMG,
            &at(1),
            false,
            &["bob@example.com".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(other.remote_images, RemoteImages::Blocked);
        let none = parse_message(SIMPLE, &at(1), true, &[], false).unwrap();
        assert_eq!(none.remote_images, RemoteImages::None);
        assert_eq!(none.trackers_blocked, 0);
    }

    const TRACKED_MAIL: &[u8] = b"From: Ana <Ana@Example.com>\r\nSubject: digest\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"https://img.example/banner.png\" width=\"600\" height=\"200\"><img src=\"https://img.example/open.gif\" width=\"1\" height=\"1\"><img src=\"https://track.hubspot.com/t.png\" width=\"20\" height=\"20\">\r\n";

    #[test]
    fn parse_message_counts_trackers_and_keeps_them_blocked_when_showing_images() {
        use crate::model::RemoteImages;
        let blocked = parse_message(TRACKED_MAIL, &at(2), false, &[], false).unwrap();
        assert_eq!(blocked.remote_images, RemoteImages::Blocked);
        assert_eq!(blocked.trackers_blocked, 2);
        assert!(!blocked.html.contains("banner.png"));
        assert!(!blocked.html.contains("open.gif"));
        assert!(!blocked.html.contains("hubspot.com"));

        let shown = parse_message(TRACKED_MAIL, &at(2), true, &[], false).unwrap();
        assert_eq!(shown.remote_images, RemoteImages::Shown);
        assert_eq!(shown.trackers_blocked, 2);
        assert!(shown.html.contains("https://img.example/banner.png"));
        assert!(!shown.html.contains("open.gif"));
        assert!(!shown.html.contains("hubspot.com"));

        let trusted = parse_message(
            TRACKED_MAIL,
            &at(2),
            false,
            &["ana@example.com".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(trusted.remote_images, RemoteImages::Shown);
        assert_eq!(trusted.trackers_blocked, 2);
        assert!(trusted.html.contains("https://img.example/banner.png"));
        assert!(!trusted.html.contains("open.gif"));
        assert!(!trusted.html.contains("hubspot.com"));

        let junk = parse_message(
            TRACKED_MAIL,
            &at(2),
            true,
            &["ana@example.com".to_string()],
            true,
        )
        .unwrap();
        assert_eq!(junk.remote_images, RemoteImages::Blocked);
        assert_eq!(junk.trackers_blocked, 2);
        assert!(!junk.html.contains("banner.png"));
    }
}

#[cfg(test)]
mod folder_role_tests {
    use super::test_support::folder;
    use super::*;

    #[test]
    fn names_map_to_roles_in_many_languages_ignoring_case_and_accents() {
        let cases = [
            ("Deleted Items", SpecialRole::Trash),
            ("PAPELERA", SpecialRole::Trash),
            ("Itens excluídos", SpecialRole::Trash),
            ("itens excluidos", SpecialRole::Trash),
            ("Éléments supprimés", SpecialRole::Trash),
            ("Gelöschte Elemente", SpecialRole::Trash),
            ("Verwijderde items", SpecialRole::Trash),
            ("Bin", SpecialRole::Trash),
            ("Junk E-mail", SpecialRole::Junk),
            ("Correo no deseado", SpecialRole::Junk),
            ("Courrier indésirable", SpecialRole::Junk),
            ("Junk-E-Mail", SpecialRole::Junk),
            ("Drafts", SpecialRole::Drafts),
            ("Entwürfe", SpecialRole::Drafts),
            ("Concepten", SpecialRole::Drafts),
            ("Sent Items", SpecialRole::Sent),
            ("Elementos enviados", SpecialRole::Sent),
            ("Envoyés", SpecialRole::Sent),
            ("Verzonden items", SpecialRole::Sent),
            ("Archivo", SpecialRole::Archive),
            ("Archief", SpecialRole::Archive),
            ("Archiv", SpecialRole::Archive),
            ("[Gmail]/Papelera", SpecialRole::Trash),
            ("INBOX/Sent", SpecialRole::Sent),
        ];
        for (name, role) in cases {
            assert_eq!(name_role(name, Some("/")), Some(role), "{name}");
        }
        assert_eq!(name_role("INBOX.Sent", Some(".")), Some(SpecialRole::Sent));
        assert_eq!(
            name_role("inbox.Drafts", Some(".")),
            Some(SpecialRole::Drafts)
        );
    }

    #[test]
    fn trash_container_must_use_the_advertised_delimiter() {
        assert_eq!(name_role("INBOX.Trash", Some("/")), None);
        assert_eq!(name_role("INBOX/Trash", Some(".")), None);
        assert_eq!(name_role("INBOX.Trash", None), None);
        assert_eq!(
            name_role("INBOX.Trash", Some(".")),
            Some(SpecialRole::Trash)
        );
        assert_eq!(
            name_role("INBOX/Trash", Some("/")),
            Some(SpecialRole::Trash)
        );
    }

    #[test]
    fn nested_or_unknown_names_have_no_role() {
        assert_eq!(name_role("Projects/Sent", Some("/")), None);
        assert_eq!(name_role("INBOX/Work/Trash", Some("/")), None);
        assert_eq!(name_role("Receipts", Some("/")), None);
        assert_eq!(name_role("INBOX", Some("/")), None);
        assert_eq!(name_role("Trash.Old", Some(".")), None);
    }

    #[test]
    fn special_use_flags_win_over_names() {
        let mut list = vec![
            folder("Trash", None),
            folder("Bin2", Some(SpecialRole::Trash)),
            folder("Drafts", None),
            folder("Junk E-mail", None),
        ];
        assign_name_roles(&mut list);
        assert_eq!(list[0].role, None);
        assert_eq!(list[1].role, Some(SpecialRole::Trash));
        assert_eq!(list[2].role, Some(SpecialRole::Drafts));
        assert_eq!(list[3].role, Some(SpecialRole::Junk));
    }

    #[test]
    fn several_name_matches_pick_the_root_folder() {
        let mut list = vec![
            folder("INBOX/Sent", None),
            folder("Enviados", None),
            folder("Sent Items", None),
        ];
        assign_name_roles(&mut list);
        let sent: Vec<_> = list
            .iter()
            .filter(|f| f.role == Some(SpecialRole::Sent))
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(sent, ["Enviados"]);
    }

    #[test]
    fn move_target_uses_the_server_delimiter() {
        assert_eq!(
            move_target("A/Notes", Some("B"), Some("/")).unwrap(),
            "B/Notes"
        );
        assert_eq!(
            move_target("INBOX.A.Notes", Some("INBOX.B"), Some(".")).unwrap(),
            "INBOX.B.Notes"
        );
        assert_eq!(move_target("A/Notes", None, Some("/")).unwrap(), "Notes");
        assert_eq!(
            move_target("A.Notes", Some(""), Some(".")).unwrap(),
            "Notes"
        );
        assert!(move_target("A", Some("A"), Some("/")).is_err());
        assert!(move_target("A", Some("A/B"), Some("/")).is_err());
        assert!(move_target("A", Some("B"), None).is_err());
        assert_eq!(move_target("AB", Some("A"), Some("/")).unwrap(), "A/AB");
    }

    #[test]
    fn only_trash_and_junk_can_be_emptied() {
        assert!(can_empty(Some(SpecialRole::Trash)));
        assert!(can_empty(Some(SpecialRole::Junk)));
        for role in [
            Some(SpecialRole::Inbox),
            Some(SpecialRole::Sent),
            Some(SpecialRole::Drafts),
            Some(SpecialRole::Archive),
            Some(SpecialRole::All),
            None,
        ] {
            assert!(!can_empty(role));
        }
    }

    #[test]
    fn uid_ranges_compress_uids() {
        assert_eq!(uid_ranges(&[9, 1, 2, 3, 7, 10, 2]), "1:3,7,9:10");
        assert_eq!(uid_ranges(&[5]), "5");
    }
}

#[cfg(test)]
mod special_folder_tests {
    use super::test_support::{at_in, folder, fref};
    use super::*;
    use crate::error::ErrorKind;

    fn mapping(role: SpecialRole, path: &str) -> SpecialFolders {
        let mut m = SpecialFolders::default();
        assert!(m.set(role, Some(path.into())));
        m
    }

    #[test]
    fn manual_mapping_beats_special_use_which_beats_names() {
        // "Trash" is only a name; "Bin2" carries SPECIAL-USE; "Basura" is the manual choice.
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", None),
            folder("Bin2", Some(SpecialRole::Trash)),
            folder("Basura", None),
        ];
        assign_name_roles(&mut list);
        apply_special_folders(&mut list, &SpecialFolders::default());
        assert_eq!(
            list[2].role,
            Some(SpecialRole::Trash),
            "SPECIAL-USE beats the name table"
        );
        assert_eq!(list[1].role, None);
        apply_special_folders(&mut list, &mapping(SpecialRole::Trash, "Basura"));
        assert_eq!(
            list[3].role,
            Some(SpecialRole::Trash),
            "manual beats SPECIAL-USE"
        );
        assert_eq!(
            list[2].role, None,
            "the role is taken from the other folder"
        );
        assert_eq!(
            list.iter()
                .filter(|f| f.role == Some(SpecialRole::Trash))
                .count(),
            1
        );
    }

    #[test]
    fn a_path_mapped_to_two_roles_serves_neither_and_stays_protected() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Entwürfe", Some(SpecialRole::Drafts)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Basura", None),
        ];
        let mut both = mapping(SpecialRole::Trash, "Basura");
        assert!(both.set(crate::model::SpecialRole::Drafts, Some("Basura".into())));
        assert_eq!(both.conflicts().len(), 2);
        assert!(both.ensure_distinct().is_err());
        apply_special_folders(&mut list, &both);
        assert!(
            list.iter()
                .all(|f| f.role != Some(SpecialRole::Trash) && f.role != Some(SpecialRole::Drafts)),
            "{list:?}"
        );
        assert_eq!(list[3].role, None);
        // A different, non-conflicting role of the same mapping still applies.
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Entwürfe".into())));
        apply_special_folders(&mut list, &both);
        assert_eq!(list[1].role, Some(SpecialRole::Sent));
    }

    #[tokio::test]
    async fn a_folder_mapped_to_two_roles_cannot_be_renamed_or_deleted() {
        use crate::folder_management::Mutation;
        let mut both = mapping(SpecialRole::Trash, "Work");
        assert!(both.set(crate::model::SpecialRole::Drafts, Some("Work".into())));
        for mutation in [Mutation::Rename("Work", "Other"), Mutation::Delete("Work")] {
            let (result, commands) =
                super::core_tests::folder_transcript_with("SPECIAL-USE", "OK", mutation, &both)
                    .await;
            assert!(result.is_err());
            assert!(
                !commands
                    .iter()
                    .any(|c| c.starts_with("RENAME") || c.starts_with("DELETE")),
                "{commands:?}"
            );
        }
    }

    #[test]
    fn a_mapping_to_a_missing_unselectable_or_inbox_folder_is_ignored() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Container", None),
        ];
        list[2].selectable = false;
        for bad in ["Gone", "Container", "INBOX"] {
            apply_special_folders(&mut list, &mapping(SpecialRole::Trash, bad));
            assert_eq!(list[1].role, Some(SpecialRole::Trash), "{bad}");
            assert_eq!(list[0].role, Some(SpecialRole::Inbox), "{bad}");
        }
    }

    #[test]
    fn unknown_roles_and_blank_paths_are_not_stored() {
        let mut m = SpecialFolders::default();
        assert!(!m.set(crate::model::SpecialRole::Inbox, Some("X".into())));
        assert!(m.set(crate::model::SpecialRole::Trash, Some("  ".into())));
        assert!(m.is_empty());
        assert!(m.set(crate::model::SpecialRole::Sent, Some(" Enviados ".into())));
        assert_eq!(m.get(SpecialRole::Sent), Some("Enviados"));
        assert!(m.set(crate::model::SpecialRole::Sent, None));
        assert!(m.is_empty());
    }

    #[test]
    fn delete_plan_moves_to_trash_expunges_inside_it_and_refuses_without_one() {
        let with = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Basura", Some(SpecialRole::Trash)),
        ];
        assert_eq!(
            delete_plan(&with, "INBOX").unwrap(),
            DeletePlan::MoveTo("Basura".into())
        );
        assert_eq!(
            delete_plan(&with, "Basura").unwrap(),
            DeletePlan::ExpungeInPlace
        );
        let without = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Misc", None),
        ];
        assert!(matches!(
            delete_plan(&without, "INBOX"),
            Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
        ));
        assert_eq!(
            delete_plan(&without, "INBOX")
                .unwrap_err()
                .detail()
                .as_deref(),
            Some("trash")
        );
    }

    async fn delete_transcript(
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_in("INBOX", caps, list, mapping).await
    }

    async fn delete_transcript_in(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_perm(folder, caps, list, mapping, true).await
    }

    async fn delete_transcript_perm(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
        allow_permanent: bool,
    ) -> (AppResult<()>, Vec<String>) {
        delete_transcript_bound(folder, caps, list, mapping, allow_permanent, 7).await
    }

    /// The server's folders have UIDVALIDITY 7.
    async fn delete_transcript_bound(
        folder: &str,
        caps: &str,
        list: &str,
        mapping: &SpecialFolders,
        allow_permanent: bool,
        validity: u32,
    ) -> (AppResult<()>, Vec<String>) {
        ImapScript::new()
            .caps(caps)
            .list(list)
            .exists(3)
            .validity(7)
            .run_connected(|mut session, caps| async move {
                let result = delete_messages(
                    &mut session,
                    &caps,
                    &fref(folder, validity),
                    &[4, 5],
                    mapping,
                    allow_permanent,
                )
                .await
                .map(|_| ());
                (result, session)
            })
            .await
    }

    const NO_TRASH: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura vieja\"\r\n";

    #[tokio::test]
    async fn delete_without_a_known_trash_fails_typed_and_changes_nothing() {
        let (result, commands) =
            delete_transcript("MOVE UIDPLUS", NO_TRASH, &SpecialFolders::default()).await;
        assert!(
            matches!(
                result,
                Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
            ),
            "{result:?}"
        );
        assert!(
            commands
                .iter()
                .all(|c| c.starts_with("LIST ") || c == "CAPABILITY"),
            "{commands:?}"
        );
        assert!(!commands.iter().any(|c| c.contains("STORE")
            || c.contains("EXPUNGE")
            || c.contains("MOVE")
            || c.contains("COPY")
            || c.starts_with("SELECT")));
    }

    #[tokio::test]
    async fn delete_with_a_mapped_trash_moves_there() {
        let (result, commands) = delete_transcript(
            "MOVE UIDPLUS",
            NO_TRASH,
            &mapping(SpecialRole::Trash, "Basura vieja"),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands
                .iter()
                .any(|c| c == "UID MOVE 4,5 \"Basura vieja\""),
            "{commands:?}"
        );
        assert!(!commands.iter().any(|c| c.contains("EXPUNGE")));
    }

    #[tokio::test]
    async fn delete_without_move_copies_then_expunges_only_those_uids() {
        let (result, commands) = delete_transcript(
            "UIDPLUS",
            NO_TRASH,
            &mapping(SpecialRole::Trash, "Basura vieja"),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let tail: Vec<&str> = commands
            .iter()
            .skip_while(|c| !c.starts_with("SELECT"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            tail,
            [
                "SELECT \"INBOX\"",
                "UID COPY 4,5 \"Basura vieja\"",
                "UID STORE 4:5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 4:5"
            ]
        );
    }

    #[tokio::test]
    async fn permanent_delete_without_permission_is_refused_and_changes_nothing() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let (result, commands) = delete_transcript_perm(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            false,
        )
        .await;
        assert!(
            matches!(result, Err(AppError::ConfirmPermanent)),
            "{result:?}"
        );
        assert_eq!(
            AppError::ConfirmPermanent.kind(),
            ErrorKind::ConfirmPermanentDelete
        );
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.contains("MOVE")
                || c.contains("COPY")
                || c.starts_with("SELECT")),
            "{commands:?}"
        );
        // A mapping that makes the source the Trash is refused the same way.
        let list = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura\"\r\n";
        let (result, commands) = delete_transcript_perm(
            "Basura",
            "MOVE UIDPLUS",
            list,
            &mapping(SpecialRole::Trash, "Basura"),
            false,
        )
        .await;
        assert!(
            matches!(result, Err(AppError::ConfirmPermanent)),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        // Moving to Trash needs no permission.
        let (result, commands) = delete_transcript_perm(
            "INBOX",
            "MOVE UIDPLUS",
            list,
            &mapping(SpecialRole::Trash, "Basura"),
            false,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands.iter().any(|c| c.starts_with("UID MOVE 4,5")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn permanent_delete_needs_the_matching_uidvalidity() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mutates = |commands: &[String]| {
            commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE"))
        };
        // Mismatched: selected to compare, but no STORE or EXPUNGE, and the error is the typed one.
        let (result, commands) = delete_transcript_bound(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            true,
            8,
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!mutates(&commands), "{commands:?}");
        // Matching: proceeds with exactly those UIDs.
        let (result, commands) = delete_transcript_bound(
            "Trash",
            "MOVE UIDPLUS",
            list,
            &SpecialFolders::default(),
            true,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let tail: Vec<&str> = commands
            .iter()
            .skip_while(|c| !c.starts_with("SELECT"))
            .map(String::as_str)
            .collect();
        assert_eq!(
            tail,
            [
                "SELECT \"Trash\"",
                "UID STORE 4:5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 4:5"
            ]
        );
        // Moving to Trash is bound too: a mismatched validity sends no MOVE or COPY.
        let trash_list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let moves = |commands: &[String]| {
            commands.iter().any(|c| {
                c.contains("MOVE") && c.starts_with("UID")
                    || c.contains("COPY")
                    || c.contains("EXPUNGE")
            })
        };
        let (result, commands) = delete_transcript_bound(
            "INBOX",
            "MOVE UIDPLUS",
            trash_list,
            &SpecialFolders::default(),
            false,
            8,
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!moves(&commands), "{commands:?}");
        let (result, commands) = delete_transcript_bound(
            "INBOX",
            "MOVE UIDPLUS",
            trash_list,
            &SpecialFolders::default(),
            false,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(
            commands.iter().any(|c| c == "UID MOVE 4,5 \"Trash\""),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn permanent_delete_in_trash_without_uidplus_is_refused_without_any_mutation() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let (result, commands) =
            delete_transcript_in("Trash", "MOVE", list, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Unsupported(Capability::Uidplus))),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE") || c.starts_with("SELECT")),
            "{commands:?}"
        );
        let (result, commands) =
            delete_transcript_in("Trash", "UIDPLUS", list, &SpecialFolders::default()).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands
                .iter()
                .filter(|c| c.contains("EXPUNGE"))
                .collect::<Vec<_>>(),
            ["UID EXPUNGE 4:5"]
        );
        assert!(!commands.iter().any(|c| c == "EXPUNGE"));
    }

    fn script_for(
        caps: &'static str,
        list: &'static str,
        validity: u32,
        refuse_return: bool,
    ) -> ImapScript {
        ImapScript::new()
            .caps(caps)
            .list(list)
            .exists(2)
            .validity(validity)
            .on_command(move |tag, command| {
                if command.starts_with("LIST ") && refuse_return && command.contains("RETURN") {
                    Action::Reply(format!("{tag} NO unsupported\r\n"))
                } else if command.starts_with("UID SEARCH ") {
                    Action::Reply(format!("* SEARCH 1 2\r\n{tag} OK search\r\n"))
                } else {
                    Action::Default
                }
            })
    }

    const TRASH_AND_WORK: &str = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n* LIST (\\HasNoChildren) \"/\" \"Work\"\r\n";

    async fn empty_with(
        caps: &'static str,
        folder: &str,
        expected: u32,
        mapping: &SpecialFolders,
    ) -> (AppResult<u32>, Vec<String>) {
        empty_bounded(caps, folder, expected, 2, mapping).await
    }

    async fn empty_bounded(
        caps: &'static str,
        folder: &str,
        expected: u32,
        max_uid: u32,
        mapping: &SpecialFolders,
    ) -> (AppResult<u32>, Vec<String>) {
        script_for(caps, TRASH_AND_WORK, 5, false)
            .run_connected(|mut session, caps| async move {
                let result = empty_folder(
                    &mut session,
                    &caps,
                    &fref(folder, expected),
                    max_uid,
                    mapping,
                )
                .await;
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn empty_folder_requires_the_confirmed_uidvalidity_and_refuses_another_generation() {
        let (result, commands) =
            empty_with("UIDPLUS", "Trash", 4, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.starts_with("UID SEARCH")),
            "{commands:?}"
        );
        let (result, commands) =
            empty_with("UIDPLUS", "Trash", 5, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 2);
        assert!(
            commands
                .iter()
                .any(|c| c == "UID STORE 1:2 +FLAGS.SILENT (\\Deleted)")
                && commands.iter().any(|c| c == "UID EXPUNGE 1:2"),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn empty_folder_only_looks_at_uids_up_to_the_confirmed_max_uid() {
        // The user confirmed a folder whose highest UID was 9: the search is 1:9, so mail that
        // arrived afterwards (UID 10 and up) can never be flagged or expunged.
        let (result, commands) =
            empty_bounded("UIDPLUS", "Trash", 5, 9, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 2);
        assert!(
            commands.iter().any(|c| c == "UID SEARCH UID 1:9"),
            "{commands:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c == "UID SEARCH ALL" || c == "EXPUNGE"),
            "{commands:?}"
        );
        // An empty confirmed folder (max UID 0) changes nothing.
        let (result, commands) =
            empty_bounded("UIDPLUS", "Trash", 5, 0, &SpecialFolders::default()).await;
        assert_eq!(result.unwrap(), 0);
        assert!(
            !commands.iter().any(|c| c.contains("STORE")
                || c.contains("EXPUNGE")
                || c.starts_with("UID SEARCH")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn empty_folder_without_uidplus_is_refused_because_it_could_not_honour_the_bound() {
        let (result, commands) = empty_with("", "Trash", 5, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Unsupported(Capability::Uidplus))),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn server_trash_cannot_be_emptied_when_its_path_has_conflicting_manual_roles() {
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        let (result, commands) = empty_with("UIDPLUS", "Trash", 5, &both).await;
        assert!(result.is_err(), "{result:?}");
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn inbox_case_alias_cannot_bypass_contested_source_guards() {
        let list = "* LIST () \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Inbox");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Inbox".into())));
        assert!(ensure_source_not_contested(&both, "INBOX").is_err());
        let (result, commands) = delete_transcript_in("INBOX", "UIDPLUS", list, &both).await;
        assert!(matches!(
            result,
            Err(AppError::Rejected {
                code: invalid::SPECIAL_FOLDER_CONTESTED,
                ..
            })
        ));
        assert!(commands.iter().all(|c| c == "CAPABILITY"), "{commands:?}");
    }

    #[tokio::test]
    async fn delete_refuses_a_contested_source_even_with_separate_trash() {
        let list = "* LIST () \"/\" \"Work\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Work");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Work".into())));
        let (result, commands) = delete_transcript_in("Work", "UIDPLUS", list, &both).await;
        assert!(matches!(
            result,
            Err(AppError::Rejected {
                code: invalid::SPECIAL_FOLDER_CONTESTED,
                ..
            })
        ));
        assert!(
            commands
                .iter()
                .all(|c| c.starts_with("LIST ") || c == "CAPABILITY"),
            "{commands:?}"
        );
    }

    #[test]
    fn moves_from_a_contested_source_are_refused_and_other_sources_pass() {
        let mut both = mapping(SpecialRole::Drafts, "Work");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Work".into())));
        let err = ensure_source_not_contested(&both, "Work").unwrap_err();
        assert!(err.to_string().contains("fix Carpetas especiales first"));
        assert!(ensure_source_not_contested(&both, "INBOX").is_ok());
        assert!(ensure_source_not_contested(&mapping(SpecialRole::Trash, "Work"), "Work").is_ok());
    }

    #[tokio::test]
    async fn delete_does_not_use_a_trash_whose_path_has_conflicting_manual_roles() {
        let list =
            "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\Trash) \"/\" \"Trash\"\r\n";
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        for folder in ["INBOX", "Trash"] {
            let (result, commands) =
                delete_transcript_in(folder, "MOVE UIDPLUS", list, &both).await;
            // From the contested folder itself the guard answers first; from elsewhere Trash is unknown.
            assert!(
                match folder {
                    "Trash" => matches!(
                        result,
                        Err(AppError::Rejected {
                            code: invalid::SPECIAL_FOLDER_CONTESTED,
                            ..
                        })
                    ),
                    _ => matches!(
                        result,
                        Err(AppError::SpecialFolderMissing(SpecialRole::Trash))
                    ),
                },
                "{folder}: {result:?}"
            );
            assert!(
                !commands
                    .iter()
                    .any(|c| c.contains("MOVE") && c.starts_with("UID")
                        || c.contains("STORE")
                        || c.contains("EXPUNGE")
                        || c.contains("COPY")
                        || c.starts_with("SELECT")),
                "{commands:?}"
            );
        }
    }

    #[test]
    fn a_contested_path_keeps_no_detected_role_while_other_paths_keep_theirs() {
        let mut list = vec![
            folder("INBOX", Some(SpecialRole::Inbox)),
            folder("Trash", Some(SpecialRole::Trash)),
            folder("Spam", Some(SpecialRole::Junk)),
            folder("Entwürfe", Some(SpecialRole::Drafts)),
        ];
        let mut both = mapping(SpecialRole::Drafts, "Trash");
        assert!(both.set(crate::model::SpecialRole::Sent, Some("Trash".into())));
        apply_special_folders(&mut list, &both);
        assert_eq!(list[1].role, None);
        assert_eq!(list[2].role, Some(SpecialRole::Junk));
        assert_eq!(list[0].role, Some(SpecialRole::Inbox));
        assert_eq!(
            list[3].role, None,
            "the contested drafts role is unresolved, not given to another folder"
        );
    }

    #[tokio::test]
    async fn empty_only_applies_to_the_currently_resolved_trash_or_junk() {
        let (result, commands) = empty_with("UIDPLUS", "Work", 5, &SpecialFolders::default()).await;
        assert!(
            matches!(result, Err(AppError::Rejected { code, .. }) if code == invalid::FOLDER_NOT_EMPTYABLE),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        // The user mapped Trash to Work: the flagged \Trash folder is no longer the Trash, Work is.
        let remapped = mapping(SpecialRole::Trash, "Work");
        let (result, commands) = empty_with("UIDPLUS", "Trash", 5, &remapped).await;
        assert!(
            matches!(result, Err(AppError::Rejected { code, .. }) if code == invalid::FOLDER_NOT_EMPTYABLE),
            "{result:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.contains("STORE") || c.contains("EXPUNGE")),
            "{commands:?}"
        );
        let (result, _) = empty_with("UIDPLUS", "Work", 5, &remapped).await;
        assert_eq!(result.unwrap(), 2);
    }

    #[tokio::test]
    async fn folder_mutations_protect_mapped_special_folders_and_their_ancestors() {
        use crate::folder_management::Mutation;
        let mapped = mapping(SpecialRole::Trash, "Work/Notes");
        for mutation in [
            Mutation::Rename("Work/Notes", "Other"),
            Mutation::Delete("Work/Notes"),
            Mutation::Delete("Work"),
            Mutation::Rename("Work", "Projects"),
        ] {
            let (result, commands) =
                super::core_tests::folder_transcript_with("SPECIAL-USE", "OK", mutation, &mapped)
                    .await;
            assert!(result.is_err());
            assert!(
                !commands
                    .iter()
                    .any(|c| c.starts_with("RENAME") || c.starts_with("DELETE")),
                "{commands:?}"
            );
        }
        // The unflagged "Work/Notes" is an ordinary folder when nothing is mapped.
        let (result, commands) = super::core_tests::folder_transcript_with(
            "SPECIAL-USE",
            "OK",
            Mutation::Rename("Work/Notes", "Work/Ideas"),
            &SpecialFolders::default(),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert!(commands.iter().any(|c| c.starts_with("RENAME")));
    }

    async fn roles_with(
        caps: &'static str,
        list: &'static str,
        refuse_return: bool,
    ) -> (Vec<Folder>, Vec<String>) {
        script_for(caps, list, 1, refuse_return)
            .run_connected(|mut session, caps| async move {
                let folders = list_folders_mapped(&mut session, &caps, &SpecialFolders::default())
                    .await
                    .unwrap();
                (folders, session)
            })
            .await
    }

    #[tokio::test]
    async fn roles_request_special_use_so_a_real_trash_beats_a_name_guess() {
        // "Trash" is only a name; "Bin2" is what the server flags as \Trash.
        let list = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Trash\"\r\n* LIST (\\Trash) \"/\" \"Bin2\"\r\n";
        let (folders, commands) = roles_with("SPECIAL-USE", list, false).await;
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" * RETURN (SPECIAL-USE)"]);
        assert_eq!(
            folders
                .iter()
                .find(|f| f.role == Some(SpecialRole::Trash))
                .unwrap()
                .path,
            "Bin2"
        );
        let (_, commands) = roles_with("LIST-EXTENDED", list, false).await;
        assert_eq!(commands[1], "LIST \"\" * RETURN (SPECIAL-USE)");
        let (_, commands) = roles_with("IMAP4rev1", list, false).await;
        assert_eq!(commands, ["CAPABILITY", "LIST \"\" *"]);
        // A server that advertises it but refuses the extended form falls back to a plain LIST.
        let (folders, commands) = roles_with("SPECIAL-USE", list, true).await;
        assert_eq!(
            commands,
            [
                "CAPABILITY",
                "LIST \"\" * RETURN (SPECIAL-USE)",
                "LIST \"\" *"
            ]
        );
        assert_eq!(
            folders
                .iter()
                .find(|f| f.role == Some(SpecialRole::Trash))
                .unwrap()
                .path,
            "Bin2"
        );
    }

    // ---- spam reports and Junk remote images ----

    const REMOTE_IMG: &[u8] = b"From: Ana <Ana@Example.com>\r\nSubject: promo\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi</p><img src=\"https://img.example/p.png\">\r\n";

    #[test]
    fn junk_folder_never_loads_remote_images_even_for_trusted_or_always_show() {
        use crate::model::RemoteImages;
        let trusted = ["ana@example.com".to_string()];
        let junk = parse_message(REMOTE_IMG, &at_in("Junk", 1), true, &trusted, true).unwrap();
        assert_eq!(junk.remote_images, RemoteImages::Blocked);
        assert!(!junk.html.contains("img.example"));
        let trusted_only =
            parse_message(REMOTE_IMG, &at_in("Junk", 1), false, &trusted, true).unwrap();
        assert_eq!(trusted_only.remote_images, RemoteImages::Blocked);
        let inbox = parse_message(REMOTE_IMG, &at_in("INBOX", 1), false, &trusted, false).unwrap();
        assert_eq!(inbox.remote_images, RemoteImages::Shown);
        assert!(
            remote_images_allowed(false, true, false) && remote_images_allowed(false, false, true)
        );
        assert!(!remote_images_allowed(true, true, true));
        assert!(!remote_images_allowed(false, false, false));
    }

    #[test]
    fn junk_keywords_need_permanentflags_with_them_or_a_wildcard() {
        use async_imap::types::Flag;
        let kw = |junk, not_junk| JunkKeywords { junk, not_junk };
        assert_eq!(allows_junk_keywords(&[]), JunkKeywords::NONE);
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::Flagged, Flag::Custom("$Forwarded".into())]),
            JunkKeywords::NONE
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::Custom("$Junk".into())]),
            kw(true, false)
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Custom("$NotJunk".into())]),
            kw(false, true)
        );
        assert_eq!(
            allows_junk_keywords(&[
                Flag::Custom("$junk".into()),
                Flag::Custom("$notjunk".into())
            ]),
            JunkKeywords::ALL
        );
        assert_eq!(
            allows_junk_keywords(&[Flag::Seen, Flag::MayCreate]),
            JunkKeywords::ALL
        );
    }

    #[test]
    fn spam_plan_orders_flags_before_the_move_and_gates_keywords() {
        use SpamStep::{Move, Store};
        let st = |c: &str| Store(c.to_owned());
        assert_eq!(
            spam_plan("4,5", true, JunkKeywords::ALL),
            [
                st("UID STORE 4,5 +FLAGS.SILENT (\\Seen)"),
                st("UID STORE 4,5 +FLAGS.SILENT ($Junk)"),
                st("UID STORE 4,5 -FLAGS.SILENT ($NotJunk)"),
                Move
            ]
        );
        assert_eq!(
            spam_plan("4,5", true, JunkKeywords::NONE),
            [st("UID STORE 4,5 +FLAGS.SILENT (\\Seen)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, JunkKeywords::ALL),
            [
                st("UID STORE 4 +FLAGS.SILENT ($NotJunk)"),
                st("UID STORE 4 -FLAGS.SILENT ($Junk)"),
                Move
            ]
        );
        assert_eq!(spam_plan("4", false, JunkKeywords::NONE), [Move]);
        // Each keyword is gated on its own, in both directions.
        let only_junk = JunkKeywords {
            junk: true,
            not_junk: false,
        };
        let only_not_junk = JunkKeywords {
            junk: false,
            not_junk: true,
        };
        let seen = st("UID STORE 4 +FLAGS.SILENT (\\Seen)");
        assert_eq!(
            spam_plan("4", true, only_junk),
            [seen.clone(), st("UID STORE 4 +FLAGS.SILENT ($Junk)"), Move]
        );
        assert_eq!(
            spam_plan("4", true, only_not_junk),
            [seen, st("UID STORE 4 -FLAGS.SILENT ($NotJunk)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, only_junk),
            [st("UID STORE 4 -FLAGS.SILENT ($Junk)"), Move]
        );
        assert_eq!(
            spam_plan("4", false, only_not_junk),
            [st("UID STORE 4 +FLAGS.SILENT ($NotJunk)"), Move]
        );
    }

    #[test]
    fn spam_target_is_the_resolved_junk_or_inbox_and_asks_when_missing() {
        let with = vec![
            folder("INBOX", None),
            folder("Correo no deseado", Some(SpecialRole::Junk)),
        ];
        assert_eq!(spam_target(&with, true).unwrap(), "Correo no deseado");
        assert_eq!(spam_target(&with, false).unwrap(), "INBOX");
        let without = vec![folder("INBOX", None)];
        assert!(matches!(
            spam_target(&without, true),
            Err(AppError::SpecialFolderMissing(SpecialRole::Junk))
        ));
        assert_eq!(spam_target(&without, false).unwrap(), "INBOX");
    }

    async fn spam_transcript(
        select_extra: &str,
        spam: bool,
        validity: u32,
    ) -> (AppResult<()>, Vec<String>) {
        let select_extra = select_extra.to_owned();
        let (folder, target) = if spam {
            ("INBOX", "Junk")
        } else {
            ("Junk", "INBOX")
        };
        ImapScript::new()
            .caps("MOVE")
            .on_command(move |tag, command| {
                if command.starts_with("SELECT ") {
                    Action::Reply(format!(
                        "* 3 EXISTS\r\n{select_extra}* OK [UIDVALIDITY 7] ok\r\n{tag} OK [READ-WRITE] select\r\n"
                    ))
                } else {
                    Action::Default
                }
            })
            .run_connected(|mut session, caps| async move {
                let result = report_spam(
                    &mut session,
                    &caps,
                    &fref(folder, validity),
                    &[4, 5],
                    target,
                    spam,
                )
                .await
                .map(|_| ());
                (result, session)
            })
            .await
    }

    #[tokio::test]
    async fn spam_report_sets_keywords_before_moving_when_permanentflags_allow() {
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen \\*)] flags\r\n", true, 7).await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID STORE 4,5 +FLAGS.SILENT ($Junk)",
                "UID STORE 4,5 -FLAGS.SILENT ($NotJunk)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
        assert_eq!(
            commands.iter().filter(|c| c.starts_with("SELECT ")).count(),
            1,
            "report_spam must select the folder once: {commands:?}"
        );
        let (result, commands) = spam_transcript(
            "* OK [PERMANENTFLAGS (\\Seen $NotJunk)] flags\r\n",
            false,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        // Only $NotJunk is advertised: $Junk is not touched.
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT ($NotJunk)",
                "UID MOVE 4,5 \"INBOX\""
            ]
        );
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen $Junk)] flags\r\n", true, 7).await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID STORE 4,5 +FLAGS.SILENT ($Junk)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
    }

    #[tokio::test]
    async fn spam_report_skips_keywords_when_permanentflags_forbid_them() {
        let (result, commands) = spam_transcript(
            "* OK [PERMANENTFLAGS (\\Seen \\Flagged)] flags\r\n",
            true,
            7,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let stores: Vec<&str> = commands
            .iter()
            .filter(|c| c.starts_with("UID "))
            .map(String::as_str)
            .collect();
        assert_eq!(
            stores,
            [
                "UID STORE 4,5 +FLAGS.SILENT (\\Seen)",
                "UID MOVE 4,5 \"Junk\""
            ]
        );
    }

    #[tokio::test]
    async fn spam_report_on_a_changed_uidvalidity_changes_nothing() {
        let (result, commands) =
            spam_transcript("* OK [PERMANENTFLAGS (\\Seen \\*)] flags\r\n", true, 8).await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(
            !commands.iter().any(|c| c.starts_with("UID ")),
            "{commands:?}"
        );
    }
}

/// Every operation that acts on UIDs the interface sent goes through
/// `select_bound`: another UIDVALIDITY is refused before any FETCH, STORE,
/// COPY, MOVE or EXPUNGE.
#[cfg(test)]
mod bound_tests {
    use super::test_support::fref;
    use super::*;
    use crate::error::ErrorKind;
    use tokio::io::DuplexStream;

    const BODY: &str = "Subject: x\r\n\r\nbody";

    fn folder(validity: u32) -> FolderRef {
        fref("INBOX", validity)
    }

    /// A server whose folders report UIDVALIDITY `validity` and whose messages are `size` bytes.
    async fn scripted<T, F, Fut>(validity: u32, size: u32, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        scripted_refusing("", validity, size, run).await
    }

    /// The scripted server behind [`scripted`]: every command starting with `refuse` is answered NO.
    fn script_refusing(refuse: &'static str, validity: u32, size: u32) -> ImapScript {
        ImapScript::new()
            .caps("MOVE UIDPLUS")
            .exists(3)
            .validity(validity)
            .list("* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren \\Trash) \"/\" \"Trash\"\r\n* LIST (\\HasNoChildren \\Junk) \"/\" \"Spam\"\r\n")
            .refuse(refuse)
            .on_command(move |tag, command| {
                if !refuse.is_empty() && command.starts_with(refuse) {
                    Action::Default
                } else if command.starts_with("UID FETCH ") && command.contains("RFC822.SIZE") {
                    Action::Reply(format!(
                        "* 1 FETCH (UID 5 RFC822.SIZE {size})\r\n{tag} OK fetch\r\n"
                    ))
                } else if command.starts_with("UID FETCH ") {
                    Action::Reply(format!(
                        "* 1 FETCH (UID 5 BODY[] {{{}}}\r\n{BODY})\r\n{tag} OK fetch\r\n",
                        BODY.len()
                    ))
                } else if command.starts_with("UID SEARCH ") {
                    Action::Reply(format!("* SEARCH 5\r\n{tag} OK search\r\n"))
                } else {
                    Action::Default
                }
            })
    }

    /// [`scripted`] where every command starting with `refuse` is answered NO.
    async fn scripted_refusing<T, F, Fut>(
        refuse: &'static str,
        validity: u32,
        size: u32,
        run: F,
    ) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        script_refusing(refuse, validity, size).run(run).await
    }

    /// [`scripted`] for a session opened the way the app opens one: `run` also
    /// gets the capabilities, read once after LOGIN.
    async fn scripted_connected<T, F, Fut>(validity: u32, size: u32, run: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>, Capabilities) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        script_refusing("", validity, size).run_connected(run).await
    }

    /// [`scripted_refusing`] with the capabilities handed to `run`, as [`scripted_connected`].
    async fn scripted_refusing_connected<T, F, Fut>(
        refuse: &'static str,
        validity: u32,
        size: u32,
        run: F,
    ) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>, Capabilities) -> Fut,
        Fut: std::future::Future<Output = (T, Session<DuplexStream>)>,
    {
        script_refusing(refuse, validity, size)
            .run_connected(run)
            .await
    }

    fn touches_messages(commands: &[String]) -> bool {
        commands
            .iter()
            .any(|c| c.starts_with("UID ") || c == "EXPUNGE")
    }

    #[tokio::test]
    async fn select_bound_returns_the_mailbox_or_the_typed_stale_error() {
        let (ok, commands) = scripted(7, 10, |mut s| async move {
            (
                select_bound(&mut s, &folder(7), true)
                    .await
                    .map(|m| m.mailbox.exists),
                s,
            )
        })
        .await;
        assert_eq!(ok.unwrap(), 3);
        assert_eq!(commands, ["SELECT \"INBOX\""]);
        let (stale, commands) = scripted(8, 10, |mut s| async move {
            (select_bound(&mut s, &folder(7), false).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(stale.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["EXAMINE \"INBOX\""]);
    }

    #[tokio::test]
    async fn reading_a_message_is_bound_and_a_peek_never_selects_writable() {
        let message = folder(7).message(5);
        let peeked = message.clone();
        let (raw, commands) = scripted(7, BODY.len() as u32, |mut s| async move {
            (fetch_raw(&mut s, &peeked, true).await, s)
        })
        .await;
        assert_eq!(raw.unwrap(), BODY.as_bytes());
        assert_eq!(
            commands,
            [
                "EXAMINE \"INBOX\"",
                "UID FETCH 5 (UID RFC822.SIZE)",
                "UID FETCH 5 BODY.PEEK[]"
            ]
        );
        // Opening (not a peek) marks it seen: a writable SELECT and BODY[].
        let opened = message.clone();
        let (raw, commands) = scripted(7, BODY.len() as u32, |mut s| async move {
            (fetch_raw(&mut s, &opened, false).await, s)
        })
        .await;
        assert!(raw.is_ok());
        assert_eq!(
            commands,
            [
                "SELECT \"INBOX\"",
                "UID FETCH 5 (UID RFC822.SIZE)",
                "UID FETCH 5 BODY[]"
            ]
        );
    }

    #[tokio::test]
    async fn reading_attachments_or_a_message_of_another_generation_fetches_nothing() {
        let stale = folder(6).message(5);
        for peek in [true, false] {
            let stale = stale.clone();
            let (result, commands) = scripted(7, 10, |mut s| async move {
                (fetch_raw(&mut s, &stale, peek).await, s)
            })
            .await;
            assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
            assert!(!touches_messages(&commands), "{commands:?}");
        }
        let one = stale.clone();
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (get_attachment(&mut s, &one, 0).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (get_attachments(&mut s, &stale, &[0]).await.map(|_| ()), s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn a_message_above_the_size_cap_is_refused_before_its_body_is_downloaded() {
        let message = folder(7).message(5);
        let refused = message.clone();
        let (result, commands) = scripted(
            7,
            crate::cross_move::MAX_MESSAGE_BYTES + 1,
            |mut s| async move { (fetch_raw(&mut s, &refused, false).await, s) },
        )
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::TooLarge);
        assert_eq!(
            commands,
            ["SELECT \"INBOX\"", "UID FETCH 5 (UID RFC822.SIZE)"]
        );
        // Exactly at the cap is still opened.
        let (result, _) = scripted(
            7,
            crate::cross_move::MAX_MESSAGE_BYTES,
            |mut s| async move { (fetch_raw(&mut s, &message, true).await, s) },
        )
        .await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn flags_and_folder_wide_changes_are_refused_on_another_generation() {
        let (result, commands) = scripted(8, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[5], MessageFlag::Seen, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(!touches_messages(&commands), "{commands:?}");
        // The same call on the right generation stores exactly that flag.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[5], MessageFlag::Flagged, false).await,
                s,
            )
        })
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands,
            ["SELECT \"INBOX\"", "UID STORE 5 -FLAGS.SILENT (\\Flagged)"]
        );
        // No UIDs is refused before anything is selected.
        let (result, commands) = scripted(7, 10, |mut s| async move {
            (
                set_flag(&mut s, &folder(7), &[], MessageFlag::Seen, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Invalid);
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[tokio::test]
    async fn a_native_only_move_is_refused_on_another_generation_and_never_copies() {
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                move_messages(
                    &mut s,
                    &caps,
                    &folder(7),
                    &[5],
                    "Trash",
                    MovePolicy::NativeOnly,
                )
                .await
                .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["CAPABILITY", "SELECT \"INBOX\""]);
    }

    /// A server that refuses the EXPUNGE after the STORE worked: the failure is
    /// surfaced as "marked deleted" (never hidden), and an exact set is used.
    #[tokio::test]
    async fn a_refused_expunge_is_surfaced_not_hidden() {
        let (result, commands) =
            scripted_refusing_connected("UID EXPUNGE", 7, 10, |mut s, caps| async move {
                (remove_exact(&mut s, &caps, &folder(7), &[5, 6, 9]).await, s)
            })
            .await;
        assert!(
            matches!(result, Err(MoveError::MarkedDeleted(AppError::Imap(_)))),
            "{result:?}"
        );
        assert_eq!(
            uid_commands(&commands),
            [
                "UID STORE 5:6,9 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 5:6,9"
            ]
        );
    }

    #[tokio::test]
    async fn a_refused_store_removes_nothing_and_another_generation_is_refused_first() {
        let (result, commands) =
            scripted_refusing_connected("UID STORE", 7, 10, |mut s, caps| async move {
                (remove_exact(&mut s, &caps, &folder(7), &[5]).await, s)
            })
            .await;
        assert!(
            matches!(result, Err(MoveError::Failed(AppError::Imap(_)))),
            "{result:?}"
        );
        assert!(
            !commands.iter().any(|c| c.contains("EXPUNGE")),
            "{commands:?}"
        );
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (remove_exact(&mut s, &caps, &folder(7), &[5]).await, s)
        })
        .await;
        assert!(
            matches!(result, Err(MoveError::Failed(AppError::StaleFolder))),
            "{result:?}"
        );
        assert!(!touches_messages(&commands), "{commands:?}");
    }

    #[tokio::test]
    async fn the_role_lookup_is_one_function_and_asks_when_the_role_is_unknown() {
        let (result, _) = scripted_connected(7, 10, |mut s, caps| async move {
            (list_folders(&mut s, &caps).await, s)
        })
        .await;
        let folders = result.unwrap();
        assert_eq!(
            by_role(&folders, SpecialRole::Trash).map(|f| f.path.as_str()),
            Some("Trash")
        );
        assert_eq!(role_at(&folders, "Spam"), Some(SpecialRole::Junk));
        assert!(matches!(
            require_role(&folders, SpecialRole::Sent),
            Err(AppError::SpecialFolderMissing(SpecialRole::Sent))
        ));
    }

    /// A broken connection while fetching previews is an error (the session
    /// must be dropped), while a server refusal only leaves previews unknown.
    #[tokio::test]
    async fn previews_propagate_a_broken_connection_and_skip_a_refusal() {
        let summary = || MessageSummary {
            uid: 5,
            subject: String::new(),
            from: Vec::new(),
            to: Vec::new(),
            date: None,
            seen: false,
            flagged: false,
            answered: false,
            size: 0,
            preview: None,
            sender_verified: false,
            ..Default::default()
        };
        let (result, _) = scripted_refusing("UID FETCH", 7, 10, |mut s| async move {
            let mut rows = vec![summary()];
            (attach_previews(&mut s, &mut rows).await.map(|()| rows), s)
        })
        .await;
        assert_eq!(result.unwrap()[0].preview, None);
        assert!(matches!(unless_refused::<()>(Ok(())), Ok(Some(()))));
        assert!(matches!(
            unless_refused::<()>(Err(AppError::Imap("NO".into()))),
            Ok(None)
        ));
        assert!(matches!(
            unless_refused::<()>(Err(AppError::closed())),
            Err(AppError::Network(_))
        ));
    }

    fn uid_commands(commands: &[String]) -> Vec<&str> {
        commands
            .iter()
            .map(String::as_str)
            .filter(|c| c.starts_with("UID "))
            .collect()
    }

    #[tokio::test]
    async fn a_move_and_a_spam_report_are_refused_on_another_generation_before_any_uid_command() {
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                move_messages(&mut s, &caps, &folder(7), &[5], "Trash", MovePolicy::Any)
                    .await
                    .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                report_spam(&mut s, &caps, &folder(7), &[5], "Spam", true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert_eq!(commands, ["CAPABILITY", "SELECT \"INBOX\""]);
        // On the right generation the same move is one UID MOVE.
        let (result, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            (
                move_messages(&mut s, &caps, &folder(7), &[5], "Trash", MovePolicy::Any)
                    .await
                    .map_err(AppError::from),
                s,
            )
        })
        .await;
        assert!(result.is_ok(), "{result:?}");
        let moves = uid_commands(&commands);
        assert!(
            moves.len() == 1 && moves[0].starts_with("UID MOVE 5 "),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn deleting_is_refused_on_another_generation_and_a_permanent_delete_needs_the_confirmation()
     {
        let mapping = &crate::model::SpecialFolders::default();
        // INBOX -> Trash is a move: bound by select_bound before UID MOVE.
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                delete_messages(&mut s, &caps, &folder(7), &[5], mapping, false).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Inside Trash it is permanent: refused without the confirmation, nothing selected.
        let (result, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            (
                delete_messages(&mut s, &caps, &fref("Trash", 7), &[5], mapping, false).await,
                s,
            )
        })
        .await;
        assert_eq!(
            result.unwrap_err().kind(),
            ErrorKind::ConfirmPermanentDelete
        );
        assert!(
            !commands
                .iter()
                .any(|c| c.starts_with("SELECT") || c.starts_with("UID ")),
            "{commands:?}"
        );
        // Confirmed, but another generation: still nothing is flagged or expunged.
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                delete_messages(&mut s, &caps, &fref("Trash", 7), &[5], mapping, true).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
    }

    #[tokio::test]
    async fn emptying_a_folder_is_bound_to_its_generation_and_to_the_confirmed_max_uid() {
        let mapping = &crate::model::SpecialFolders::default();
        let (result, commands) = scripted_connected(8, 10, |mut s, caps| async move {
            (
                empty_folder(&mut s, &caps, &fref("Trash", 7), 5, mapping).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StaleFolder);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Only UIDs up to the confirmed maximum are searched, flagged and expunged.
        let (result, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            (
                empty_folder(&mut s, &caps, &fref("Trash", 7), 5, mapping).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap(), 1);
        assert_eq!(
            uid_commands(&commands),
            [
                "UID SEARCH UID 1:5",
                "UID STORE 5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 5"
            ]
        );
        // Nothing was confirmed (an empty folder): nothing is searched or removed.
        let (result, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            (
                empty_folder(&mut s, &caps, &fref("Trash", 7), 0, mapping).await,
                s,
            )
        })
        .await;
        assert_eq!(result.unwrap(), 0);
        assert!(uid_commands(&commands).is_empty(), "{commands:?}");
        // Only Trash and Junk can be emptied.
        let (result, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            (empty_folder(&mut s, &caps, &folder(7), 5, mapping).await, s)
        })
        .await;
        assert_eq!(result.unwrap_err().kind(), ErrorKind::Invalid);
        assert!(
            !commands.iter().any(|c| c.starts_with("SELECT")),
            "{commands:?}"
        );
    }

    #[test]
    fn starttls_waits_for_no_second_greeting_after_the_upgrade() {
        assert!(greeting_follows_handshake(&Security::Tls));
        assert!(!greeting_follows_handshake(&Security::StartTls));
    }

    #[tokio::test]
    async fn folder_snapshot_reports_the_generation_and_the_highest_uid() {
        let (snapshot, commands) = scripted(7, 10, |mut s| async move {
            (folder_snapshot(&mut s, "INBOX").await, s)
        })
        .await;
        let snapshot = snapshot.unwrap();
        assert_eq!((snapshot.count, snapshot.uid_validity), (3, 7));
        // Without UIDNEXT in the answer the highest UID is read from the server.
        assert_eq!(snapshot.max_uid, 5);
        assert_eq!(
            commands.first().map(String::as_str),
            Some("EXAMINE \"INBOX\"")
        );
    }

    #[tokio::test]
    async fn capabilities_read_once_per_connection_across_operations() {
        let (results, commands) = scripted_connected(7, 10, |mut s, caps| async move {
            let moved =
                move_messages(&mut s, &caps, &folder(7), &[5], "Trash", MovePolicy::Any).await;
            let listed = list_folders(&mut s, &caps).await;
            let slice = list_slice(&mut s, &caps, "INBOX", 0, 10, None, &Judge::default()).await;
            ((moved, listed, slice), s)
        })
        .await;
        let (moved, listed, slice) = results;
        assert!(moved.is_ok());
        assert!(listed.is_ok());
        assert!(slice.is_ok());
        assert_eq!(
            commands
                .iter()
                .filter(|c| c.as_str() == "CAPABILITY")
                .count(),
            1,
            "{commands:?}"
        );
        assert!(commands.iter().any(|c| c == "UID MOVE 5 \"Trash\""));
    }

    #[tokio::test]
    async fn reconnect_reads_capabilities_again() {
        // Each connection reads what its own server advertises now: a new
        // connection after a drop is a new read, not a copy of the old one.
        let (first, first_commands) = ImapScript::new()
            .caps("MOVE")
            .run_connected(|s, caps| async move { ((caps.move_cmd, caps.uidplus), s) })
            .await;
        let (second, second_commands) = ImapScript::new()
            .caps("UIDPLUS")
            .run_connected(|s, caps| async move { ((caps.move_cmd, caps.uidplus), s) })
            .await;
        assert_eq!(first, (true, false));
        assert_eq!(second, (false, true));
        for commands in [&first_commands, &second_commands] {
            assert_eq!(
                commands
                    .iter()
                    .filter(|c| c.as_str() == "CAPABILITY")
                    .count(),
                1,
                "{commands:?}"
            );
        }
    }
}

#[cfg(test)]
mod sender_verdict_tests {
    use super::*;

    const AUTHSERV: &str = "mx.mailhost.test";

    fn judge(authserv: Option<&str>) -> Judge {
        Judge {
            authserv: authserv.map(str::to_owned),
            mapping: SpecialFolders::default(),
            folders: None,
        }
    }

    fn headers(from: &str, results: &[&str]) -> Vec<u8> {
        let mut raw = String::new();
        for r in results {
            raw.push_str(&format!("Authentication-Results: {r}\r\n"));
        }
        raw.push_str(&format!("From: {from}\r\n\r\n"));
        raw.into_bytes()
    }

    #[test]
    fn a_dmarc_pass_stated_by_the_accounts_authserv_id_verifies_the_sender() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), false);
        let pass = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(v.verified(&pass, Some("ana@example.com")));
    }

    #[test]
    fn a_verdict_never_covers_an_address_other_than_the_one_shown() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), false);
        let pass = headers(
            "b@other.com",
            &["mx.mailhost.test; dmarc=pass header.from=other.com"],
        );
        assert!(v.verified(&pass, Some("B@Other.com")));
        // The envelope says a@brand.com, the header verdict is for b@other.com.
        assert!(!v.verified(&pass, Some("a@brand.com")));
        assert!(!v.verified(&pass, None));
    }

    #[test]
    fn a_forged_header_without_the_accounts_authserv_id_verifies_nothing() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), false);
        let forged = headers(
            "Ana <ana@example.com>",
            &["evil.example.net; dmarc=pass header.from=example.com"],
        );
        assert!(!v.verified(&forged, Some("ana@example.com")));
        // With the account's id still unknown nobody is verified, forged or not.
        let unknown = Verdict::new(&judge(None), false);
        let real = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(!unknown.verified(&real, Some("ana@example.com")));
    }

    #[test]
    fn junk_is_never_verified() {
        let v = Verdict::new(&judge(Some(AUTHSERV)), true);
        let pass = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        assert!(!v.verified(&pass, Some("ana@example.com")));
    }

    #[test]
    fn junk_message_yields_no_badge() {
        use crate::trusted::SenderState;
        let junk = Verdict::new(&judge(Some(AUTHSERV)), true);
        let pass = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=pass header.from=example.com"],
        );
        let fail = headers(
            "Ana <ana@example.com>",
            &["mx.mailhost.test; dmarc=fail header.from=example.com"],
        );
        let spoof = headers(
            "\"bank@bank.com\" <evil@x.com>",
            &["mx.mailhost.test; dmarc=pass header.from=x.com"],
        );
        assert_eq!(
            junk.check(&pass, Some("ana@example.com")).state(),
            SenderState::Unknown
        );
        assert_eq!(
            junk.check(&fail, Some("ana@example.com")).state(),
            SenderState::Unknown
        );
        assert_eq!(
            junk.check(&spoof, Some("evil@x.com")).state(),
            SenderState::Unknown
        );

        let inbox = Verdict::new(&judge(Some(AUTHSERV)), false);
        assert_eq!(
            inbox.check(&pass, Some("ana@example.com")).state(),
            SenderState::Verified {
                domain: "example.com".into()
            }
        );
        assert_eq!(
            inbox.check(&spoof, Some("evil@x.com")).state(),
            SenderState::Spoofed {
                shown: "bank@bank.com".into(),
                actual: "evil@x.com".into(),
            }
        );
    }

    #[test]
    fn a_listing_never_learns_an_authserv_id_so_an_unknown_id_verifies_nobody() {
        let page: Vec<Vec<u8>> = ["a.com", "b.com", "c.com", "a.com", "b.com", "d.com"]
            .iter()
            .map(|d| {
                headers(
                    &format!("x@{d}"),
                    &[&format!("mx.foreign.test; dmarc=pass header.from={d}")],
                )
            })
            .collect();
        let v = Verdict::new(&judge(None), false);
        assert_eq!(v.authserv, None);
        assert!(page.iter().all(|raw| !v.verified(raw, Some("x@a.com"))));
        // A known id stays what the account says, whatever the page carries.
        let known = Verdict::new(&judge(Some("other.test")), false);
        assert_eq!(known.authserv.as_deref(), Some("other.test"));
        assert!(page.iter().all(|raw| !known.verified(raw, Some("x@a.com"))));
    }

    #[test]
    fn a_folder_listed_as_junk_is_judged_as_junk() {
        let folders = vec![
            super::test_support::folder("INBOX", Some(SpecialRole::Inbox)),
            super::test_support::folder("Spam", Some(SpecialRole::Junk)),
        ];
        let j = judge(Some(AUTHSERV));
        assert!(Verdict::within(&j, &folders, "Spam").in_junk);
        assert!(!Verdict::within(&j, &folders, "INBOX").in_junk);
    }

    #[tokio::test]
    async fn attach_previews_skips_server_refusal_and_propagates_network_errors() {
        use super::test_support::summary;
        use super::{Action, ImapScript, attach_previews};

        let bs_reply = |tag: &str| {
            format!(
                "* 1 FETCH (UID 10 BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 13 1))\r\n{tag} OK fetch\r\n"
            )
        };
        let slice_reply = |tag: &str| {
            format!("* 1 FETCH (UID 10 BODY[1]<0> {{13}}\r\nHello preview)\r\n{tag} OK fetch\r\n")
        };

        // 1. Happy path: BODYSTRUCTURE + bounded slice populates preview.
        let (res, _) = ImapScript::new()
            .on_command(move |tag, cmd| {
                if cmd.contains("BODYSTRUCTURE") {
                    Action::Reply(bs_reply(tag))
                } else if cmd.contains("BODY.PEEK[1]") {
                    Action::Reply(slice_reply(tag))
                } else {
                    Action::Default
                }
            })
            .run(|mut s| async move {
                let mut msgs = vec![summary(10, "Hi")];
                let r = attach_previews(&mut s, &mut msgs).await.map(|()| msgs);
                (r, s)
            })
            .await;
        assert_eq!(res.unwrap()[0].preview.as_deref(), Some("Hello preview"));

        // 2. Server NO/BAD on BODYSTRUCTURE is skipped cleanly (Ok, preview stays None).
        for status in ["NO", "BAD"] {
            let (res, _) = ImapScript::new()
                .on_command(move |tag, cmd| {
                    if cmd.contains("BODYSTRUCTURE") {
                        Action::Reply(format!("{tag} {status} unsupported\r\n"))
                    } else {
                        Action::Default
                    }
                })
                .run(|mut s| async move {
                    let mut msgs = vec![summary(10, "Hi")];
                    let r = attach_previews(&mut s, &mut msgs).await.map(|()| msgs);
                    (r, s)
                })
                .await;
            assert_eq!(res.unwrap()[0].preview, None, "{status} on BODYSTRUCTURE");
        }

        // 3. Server NO on the part slice fetch is skipped cleanly (Ok, preview stays None).
        let (res, _) = ImapScript::new()
            .on_command(move |tag, cmd| {
                if cmd.contains("BODYSTRUCTURE") {
                    Action::Reply(bs_reply(tag))
                } else if cmd.contains("BODY.PEEK[1]") {
                    Action::Reply(format!("{tag} NO cannot fetch section\r\n"))
                } else {
                    Action::Default
                }
            })
            .run(|mut s| async move {
                let mut msgs = vec![summary(10, "Hi")];
                let r = attach_previews(&mut s, &mut msgs).await.map(|()| msgs);
                (r, s)
            })
            .await;
        assert_eq!(res.unwrap()[0].preview, None);

        // 4. Dropped connection on BODYSTRUCTURE propagates a Network error.
        let (res, _) = ImapScript::new()
            .on_command(|_tag, cmd| {
                if cmd.contains("BODYSTRUCTURE") {
                    Action::Drop
                } else {
                    Action::Default
                }
            })
            .run(|mut s| async move {
                let mut msgs = vec![summary(10, "Hi")];
                let r = attach_previews(&mut s, &mut msgs).await;
                (r, s)
            })
            .await;
        assert!(
            matches!(res, Err(AppError::Network(_))),
            "expected Network error on BODYSTRUCTURE drop, got {res:?}"
        );

        // 5. Dropped connection on the part slice fetch propagates a Network error.
        let (res, _) = ImapScript::new()
            .on_command(move |tag, cmd| {
                if cmd.contains("BODYSTRUCTURE") {
                    Action::Reply(bs_reply(tag))
                } else if cmd.contains("BODY.PEEK[1]") {
                    Action::Drop
                } else {
                    Action::Default
                }
            })
            .run(|mut s| async move {
                let mut msgs = vec![summary(10, "Hi")];
                let r = attach_previews(&mut s, &mut msgs).await;
                (r, s)
            })
            .await;
        assert!(
            matches!(res, Err(AppError::Network(_))),
            "expected Network error on slice drop, got {res:?}"
        );
    }

    #[tokio::test]
    async fn attach_attachments_classifies_mixed_inline_and_plain_bodystructures() {
        let bs_reply = |tag: &str| {
            format!(
                concat!(
                    "* 1 FETCH (UID 10 BODYSTRUCTURE ((\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 13 1)(\"APPLICATION\" \"PDF\" (\"NAME\" \"doc.pdf\") NIL NIL \"BASE64\" 1024 NIL (\"ATTACHMENT\" (\"FILENAME\" \"doc.pdf\"))) \"MIXED\"))\r\n",
                    "* 2 FETCH (UID 11 BODYSTRUCTURE ((\"TEXT\" \"HTML\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 40 2)(\"IMAGE\" \"PNG\" NIL \"<cid1@x>\" NIL \"BASE64\" 512 NIL (\"INLINE\" NIL)) \"RELATED\"))\r\n",
                    "* 3 FETCH (UID 12 BODYSTRUCTURE (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 13 1))\r\n",
                    "{tag} OK fetch\r\n"
                ),
                tag = tag
            )
        };
        let (res, _) = ImapScript::new()
            .on_command(move |tag, cmd| {
                if cmd.contains("BODYSTRUCTURE") {
                    Action::Reply(bs_reply(tag))
                } else {
                    Action::Default
                }
            })
            .run(|mut s| async move {
                let summary = |uid: u32, subject: &str| MessageSummary {
                    uid,
                    subject: subject.to_string(),
                    ..Default::default()
                };
                let mut msgs = vec![
                    summary(10, "Mixed"),
                    summary(11, "Inline"),
                    summary(12, "Plain"),
                ];
                let r = super::attach_attachments(&mut s, &mut msgs)
                    .await
                    .map(|()| msgs);
                (r, s)
            })
            .await;
        let msgs = res.unwrap();
        assert!(msgs[0].has_attachments);
        assert!(!msgs[1].has_attachments);
        assert!(!msgs[2].has_attachments);
    }
}

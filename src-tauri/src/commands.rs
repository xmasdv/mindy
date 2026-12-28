//! Tauri commands called by the interface, one module per area. Every mailbox
//! operation goes to the IMAP server; nothing fetched is written to disk except
//! an attachment the user explicitly saves and the message headers kept in the
//! encrypted local index (`cache.rs`), which can be switched off and erased.
//!
//! Message identity: every command that reads or changes a message takes a
//! [`MessageRef`](crate::message_ref::MessageRef) (or a `FolderRef` for
//! folder-wide actions) whose UIDVALIDITY is required and checked by
//! `imap::select_bound` before anything is fetched or changed. Commands never
//! parse or build user-facing text: errors are typed (`error.rs`).
//!
//! Every command is registered in `lib.rs` under its module path.

use std::future::Future;
use std::time::Duration;

use crate::error::AppResult;
use crate::model::Account;

pub mod accounts;
pub mod attachments;
pub mod contacts;
pub mod conversations;
pub mod folders;
pub mod identity;
pub mod messages;
pub mod outgoing;
pub mod privacy;
pub mod rules;
pub mod settings;
pub mod signatures;
pub mod subscriptions;

pub(crate) const GMAIL_IMAP_HOST: &str = "imap.gmail.com";
pub(crate) const MICROSOFT_IMAP_HOST: &str = "outlook.office365.com";
pub(crate) const MICROSOFT_SMTP_HOST: &str = "smtp-mail.outlook.com";
pub(crate) const MICROSOFT_WORK_SMTP_HOST: &str = "smtp.office365.com";
pub(crate) const SEARCH_LIMIT: usize = 100;
pub(crate) const MAX_PAGE_SIZE: u32 = 200;
/// One unreachable account must not stall a view that spans accounts. It is
/// the one per-account limit of [`fan_out`] (the central operation limit of
/// `AppState::run`, which also evicts the session when it runs out).
pub(crate) const PER_ACCOUNT_LIMIT: Duration = Duration::from_secs(30);

/// Runs `op` for every account at once and pairs each outcome with its account
/// id, in account order. The one fan-out of the views that span accounts: `op`
/// receives [`PER_ACCOUNT_LIMIT`] and must bound its session work with it
/// (`AppState::with_session_for`), so a slow account reports its own failure
/// instead of delaying the others.
pub(crate) async fn fan_out<T, F, Fut>(accounts: &[Account], op: F) -> Vec<(String, AppResult<T>)>
where
    F: Fn(&Account, Duration) -> Fut,
    Fut: Future<Output = AppResult<T>>,
{
    futures::future::join_all(accounts.iter().map(|account| {
        let id = account.id.clone();
        let outcome = op(account, PER_ACCOUNT_LIMIT);
        async move { (id, outcome.await) }
    }))
    .await
}

/// Records a failure to update the local header index. The server already did
/// what was asked, so the failure is logged, never returned.
pub(crate) fn note_index(account_id: &str, result: AppResult<()>) {
    if let Err(e) = result {
        crate::logging::log_error(account_id, crate::logging::Stage::HeaderIndex, &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::{AppError, ErrorKind};
    use crate::model::{AuthMethod, Security, ServerConfig};

    fn account(id: &str) -> Account {
        Account {
            id: id.into(),
            display_name: id.into(),
            email: format!("{id}@example.com"),
            username: id.into(),
            imap: ServerConfig {
                host: "imap.example.com".into(),
                port: 993,
                security: Security::Tls,
            },
            smtp: ServerConfig {
                host: "smtp.example.com".into(),
                port: 465,
                security: Security::Tls,
            },
            auth: AuthMethod::Password,
            check_minutes: None,
            special_folders: Default::default(),
            credential_version: 0,
            authserv_id: None,
        }
    }

    #[tokio::test]
    async fn fan_out_gives_every_account_the_one_per_account_limit() {
        let accounts = [account("a"), account("b")];
        let results = fan_out(&accounts, |_, limit| async move { Ok(limit) }).await;
        assert!(
            results
                .iter()
                .all(|(_, r)| *r.as_ref().unwrap() == PER_ACCOUNT_LIMIT)
        );
    }

    #[tokio::test]
    async fn fan_out_pairs_every_account_with_its_own_outcome_in_order() {
        let accounts = [account("a"), account("b"), account("c")];
        let results = fan_out(&accounts, |account, _limit| {
            let id = account.id.clone();
            async move {
                match id.as_str() {
                    "b" => Err(AppError::Timeout),
                    other => Ok(other.to_uppercase()),
                }
            }
        })
        .await;
        let ids: Vec<&str> = results.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(results[0].1.as_ref().unwrap(), "A");
        assert_eq!(
            results[1].1.as_ref().unwrap_err().kind(),
            ErrorKind::Timeout
        );
        assert_eq!(results[2].1.as_ref().unwrap(), "C");
    }
}

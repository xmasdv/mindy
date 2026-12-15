//! Removes a deleted account from every store that keeps per-account data.
//!
//! `remove_account` passes the stores here, so one call reaches each of them
//! once. A store that fails does not stop the others.

use crate::error::{AppError, AppResult};

/// A store that keeps data for individual accounts.
pub trait ForgetAccount {
    /// Removes what the store holds for `account_id`. Removing nothing is success.
    fn forget_account(&self, account_id: &str) -> AppResult<()>;
}

/// Calls `forget_account` once on each store, in the order given. Failures are
/// collected and returned; the caller logs them.
pub fn forget_everywhere(stores: &[&dyn ForgetAccount], account_id: &str) -> Vec<AppError> {
    stores
        .iter()
        .filter_map(|store| store.forget_account(account_id).err())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Recorder<'a> {
        name: &'static str,
        log: &'a RefCell<Vec<String>>,
        fail: bool,
    }

    impl ForgetAccount for Recorder<'_> {
        fn forget_account(&self, account_id: &str) -> AppResult<()> {
            self.log
                .borrow_mut()
                .push(format!("{}:{account_id}", self.name));
            if self.fail {
                Err(AppError::Storage(format!("{} failed", self.name)))
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn every_store_is_called_once_in_order_even_after_a_failure() {
        let log = RefCell::new(Vec::new());
        let rules = Recorder {
            name: "rules",
            log: &log,
            fail: true,
        };
        let signatures = Recorder {
            name: "signatures",
            log: &log,
            fail: false,
        };
        let identities = Recorder {
            name: "identities",
            log: &log,
            fail: true,
        };
        let stores: [&dyn ForgetAccount; 3] = [&rules, &signatures, &identities];
        let errors = forget_everywhere(&stores, "a1");
        assert_eq!(
            log.borrow().clone(),
            vec!["rules:a1", "signatures:a1", "identities:a1"]
        );
        let messages: Vec<String> = errors.iter().map(|e| e.to_string()).collect();
        assert_eq!(messages.len(), 2);
        assert!(messages[0].contains("rules failed"));
        assert!(messages[1].contains("identities failed"));
    }

    #[test]
    fn no_failures_returns_nothing_to_report() {
        let log = RefCell::new(Vec::new());
        let only = Recorder {
            name: "only",
            log: &log,
            fail: false,
        };
        let stores: [&dyn ForgetAccount; 1] = [&only];
        assert!(forget_everywhere(&stores, "a2").is_empty());
        assert_eq!(log.borrow().clone(), vec!["only:a2"]);
    }
}

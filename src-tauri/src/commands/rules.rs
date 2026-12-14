//! Mail rules (per account). "Apply now" runs one rule on the current INBOX
//! with the account's special-folder mapping, exactly as the new-mail watcher does.

use tauri::State;

use crate::error::AppResult;
use crate::rules::{ApplyResult, Rule, RuleEnv, RuleList, RuleStore};
use crate::state::AppState;

#[tauri::command]
pub async fn list_rules(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    account_id: String,
) -> AppResult<RuleList> {
    state.account(&account_id).await?;
    store.list_all(&account_id)
}

#[tauri::command]
pub async fn save_rule(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    rule: Rule,
) -> AppResult<Rule> {
    state.account(&rule.account_id).await?;
    store.save(rule)
}

#[tauri::command]
pub async fn delete_rule(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    account_id: String,
    id: String,
) -> AppResult<()> {
    state.account(&account_id).await?;
    store.delete(&account_id, &id)
}

#[tauri::command]
pub async fn reorder_rules(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    account_id: String,
    ids: Vec<String>,
) -> AppResult<Vec<Rule>> {
    state.account(&account_id).await?;
    store.reorder(&account_id, &ids)
}

/// Runs one rule on the messages currently in the account's INBOX.
#[tauri::command]
pub async fn apply_rule_now(
    state: State<'_, AppState>,
    store: State<'_, RuleStore>,
    rule_id: String,
) -> AppResult<ApplyResult> {
    let rule = store.find(&rule_id)?;
    let lock = store.account_lock(&rule.account_id);
    let mapping = state.account(&rule.account_id).await?.special_folders;
    state
        .with_session_once(&rule.account_id, |s, caps| {
            let rule = rule.clone();
            let (lock, mapping) = (lock.clone(), mapping.clone());
            Box::pin(async move {
                let env = RuleEnv {
                    account_id: &rule.account_id,
                    lock: &lock,
                    mapping: &mapping,
                };
                crate::rules::apply_now(s, caps, &env, &rule).await
            })
        })
        .await
}

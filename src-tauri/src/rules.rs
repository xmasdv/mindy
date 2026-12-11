//! Mail rules: "when a message matches these conditions, do these actions".
//!
//! Rules are entered by the user and kept per account in `rules.json` in the
//! app config directory (no message data is stored). They run inside Mindy:
//! on new INBOX mail (see `watch.rs`) and on demand for the current INBOX.
//! Evaluation ([`plan`]) is pure; the IMAP part only uses guarded, targeted
//! operations (UID MOVE / UID STORE) and never a mailbox-wide EXPUNGE.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_imap::Session;
use serde::{Deserialize, Serialize};

use crate::drafts::Stream;
use crate::error::{AppError, AppResult};
use crate::imap;
use crate::model::Address;
use crate::notifications::NewMessage;
use crate::store::write_atomic;
use crate::unified::INBOX;

const FILE_NAME: &str = "rules.json";

/// Most rules one account may have, and the most conditions or actions in one.
pub const MAX_RULES: usize = 200;
pub const MAX_ITEMS: usize = 10;
const MAX_TEXT: usize = 256;

/// The most existing messages "apply now" handles in one run.
pub const APPLY_NOW_LIMIT: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    From,
    To,
    Subject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Contains,
    Equals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchMode {
    All,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub field: Field,
    pub op: Op,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    Move { folder: String },
    MarkRead,
    Flag,
    Junk,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    #[serde(default)]
    pub id: String,
    pub account_id: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    pub name: String,
    pub conditions: Vec<Condition>,
    #[serde(rename = "match")]
    pub match_mode: MatchMode,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub stop_processing: bool,
}

/// What a rule looks at: the envelope of one message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub subject: String,
}

fn candidates(field: Field, facts: &Facts) -> Vec<&str> {
    match field {
        Field::Subject => vec![facts.subject.as_str()],
        Field::From => address_texts(&facts.from),
        Field::To => address_texts(&facts.to),
    }
}

/// Every address contributes its email and, when it has one, its name.
fn address_texts(list: &[Address]) -> Vec<&str> {
    let mut out = Vec::new();
    for a in list {
        out.push(a.email.as_str());
        if let Some(name) = a.name.as_deref().filter(|n| !n.trim().is_empty()) {
            out.push(name);
        }
    }
    out
}

/// Case-insensitive; `equals` ignores surrounding spaces.
fn condition_matches(condition: &Condition, facts: &Facts) -> bool {
    let wanted = condition.value.trim().to_lowercase();
    candidates(condition.field, facts).into_iter().any(|text| match condition.op {
        Op::Contains => text.to_lowercase().contains(&wanted),
        Op::Equals => text.trim().to_lowercase() == wanted,
    })
}

/// Whether a rule's conditions hold (ignores `enabled`). A rule without
/// conditions never matches.
pub fn rule_matches(rule: &Rule, facts: &Facts) -> bool {
    if rule.conditions.is_empty() {
        return false;
    }
    match rule.match_mode {
        MatchMode::All => rule.conditions.iter().all(|c| condition_matches(c, facts)),
        MatchMode::Any => rule.conditions.iter().any(|c| condition_matches(c, facts)),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    Folder(String),
    Junk,
}

/// What to do with one message after every rule has been looked at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub mark_read: bool,
    pub flag: bool,
    pub destination: Option<Destination>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        *self == Plan::default()
    }
}

/// Evaluates the enabled rules in order. Matching rules add their actions;
/// the first move (or junk) decides where the message goes. Processing ends
/// after a rule with `stop_processing`, and after a rule that moved the
/// message (later rules could no longer reach it in the INBOX).
pub fn plan(rules: &[Rule], facts: &Facts) -> Plan {
    let mut plan = Plan::default();
    for rule in rules.iter().filter(|r| r.enabled) {
        if !rule_matches(rule, facts) {
            continue;
        }
        for action in &rule.actions {
            match action {
                Action::MarkRead => plan.mark_read = true,
                Action::Flag => plan.flag = true,
                Action::Move { folder } => {
                    plan.destination.get_or_insert_with(|| Destination::Folder(folder.clone()));
                }
                Action::Junk => {
                    plan.destination.get_or_insert(Destination::Junk);
                }
            }
        }
        if rule.stop_processing || plan.destination.is_some() {
            break;
        }
    }
    plan
}

/// Checks and normalizes a rule entered by the user.
pub fn validate(rule: &Rule) -> AppResult<Rule> {
    let invalid = |m: &str| Err(AppError::Invalid(m.to_string()));
    let text_ok = |s: &str| !s.is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control);
    let mut rule = rule.clone();
    rule.name = rule.name.trim().to_string();
    if rule.account_id.trim().is_empty() {
        return invalid("A rule needs an account");
    }
    if rule.name.is_empty() || rule.name.chars().count() > 100 || rule.name.chars().any(char::is_control) {
        return invalid("Give the rule a name (up to 100 characters)");
    }
    if rule.conditions.is_empty() || rule.conditions.len() > MAX_ITEMS {
        return invalid("A rule needs between 1 and 10 conditions");
    }
    for c in &mut rule.conditions {
        c.value = c.value.trim().to_string();
        if !text_ok(&c.value) {
            return invalid("Every condition needs a value (up to 256 characters)");
        }
    }
    if rule.actions.is_empty() || rule.actions.len() > MAX_ITEMS {
        return invalid("A rule needs between 1 and 10 actions");
    }
    for a in &mut rule.actions {
        if let Action::Move { folder } = a {
            *folder = folder.trim().to_string();
            if !text_ok(folder) {
                return invalid("Choose the folder to move to");
            }
        }
    }
    Ok(rule)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Data {
    #[serde(default)]
    rules: Vec<Rule>,
}

/// All accounts' rules in one file; the order within an account is the order
/// the rules run in.
pub struct RuleStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl RuleStore {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE_NAME), lock: Mutex::new(()) }
    }

    fn read(&self) -> AppResult<Data> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Data::default()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        serde_json::from_slice(&raw).map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))
    }

    fn write(&self, data: &Data) -> AppResult<()> {
        let json = serde_json::to_vec_pretty(data).map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list(&self, account_id: &str) -> AppResult<Vec<Rule>> {
        let _guard = self.guard();
        Ok(self.read()?.rules.into_iter().filter(|r| r.account_id == account_id).collect())
    }

    pub fn get(&self, account_id: &str, id: &str) -> AppResult<Rule> {
        self.list(account_id)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| AppError::Invalid("Rule not found".into()))
    }

    /// Finds a rule by id in any account.
    pub fn find(&self, id: &str) -> AppResult<Rule> {
        let _guard = self.guard();
        self.read()?
            .rules
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(|| AppError::Invalid("Rule not found".into()))
    }

    /// The enabled rules of an account, in running order.
    pub fn enabled(&self, account_id: &str) -> AppResult<Vec<Rule>> {
        Ok(self.list(account_id)?.into_iter().filter(|r| r.enabled).collect())
    }

    /// Adds a rule (empty id) at the end of its account's list, or replaces
    /// the rule with that id. A rule never changes account.
    pub fn save(&self, rule: Rule) -> AppResult<Rule> {
        let mut rule = validate(&rule)?;
        let _guard = self.guard();
        let mut data = self.read()?;
        if rule.id.is_empty() {
            if data.rules.iter().filter(|r| r.account_id == rule.account_id).count() >= MAX_RULES {
                return Err(AppError::Invalid("Too many rules for this account".into()));
            }
            rule.id = uuid::Uuid::new_v4().to_string();
            data.rules.push(rule.clone());
        } else {
            let existing = data
                .rules
                .iter_mut()
                .find(|r| r.id == rule.id && r.account_id == rule.account_id)
                .ok_or_else(|| AppError::Invalid("Rule not found".into()))?;
            *existing = rule.clone();
        }
        self.write(&data)?;
        Ok(rule)
    }

    pub fn delete(&self, account_id: &str, id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let index = data
            .rules
            .iter()
            .position(|r| r.id == id && r.account_id == account_id)
            .ok_or_else(|| AppError::Invalid("Rule not found".into()))?;
        data.rules.remove(index);
        self.write(&data)
    }

    /// Puts an account's rules in the given order; `ids` must be exactly the
    /// account's rule ids.
    pub fn reorder(&self, account_id: &str, ids: &[String]) -> AppResult<Vec<Rule>> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let mut mine: BTreeMap<String, Rule> = data
            .rules
            .iter()
            .filter(|r| r.account_id == account_id)
            .map(|r| (r.id.clone(), r.clone()))
            .collect();
        let unique: HashSet<&String> = ids.iter().collect();
        if unique.len() != ids.len() || ids.len() != mine.len() || ids.iter().any(|id| !mine.contains_key(id)) {
            return Err(AppError::Invalid("The new order must list every rule once".into()));
        }
        let mut ordered = ids.iter().map(|id| mine.remove(id).expect("checked above"));
        for slot in data.rules.iter_mut().filter(|r| r.account_id == account_id) {
            *slot = ordered.next().expect("same count");
        }
        self.write(&data)?;
        Ok(data.rules.into_iter().filter(|r| r.account_id == account_id).collect())
    }

    pub fn forget_account(&self, account_id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut data = self.read()?;
        let before = data.rules.len();
        data.rules.retain(|r| r.account_id != account_id);
        if data.rules.len() != before {
            self.write(&data)?;
        }
        Ok(())
    }
}

/// The SEARCH program that finds candidates for a rule on the server. The
/// server matches substrings, so `equals` conditions are checked again
/// locally (see [`rule_matches`]).
pub fn search_criteria(rule: &Rule) -> String {
    let parts: Vec<String> = rule
        .conditions
        .iter()
        .map(|c| {
            let key = match c.field {
                Field::From => "FROM",
                Field::To => "TO",
                Field::Subject => "SUBJECT",
            };
            format!("{key} {}", imap::quote(&c.value))
        })
        .collect();
    let program = match rule.match_mode {
        MatchMode::All => parts.join(" "),
        MatchMode::Any => or_chain(&parts),
    };
    format!("CHARSET UTF-8 {program}")
}

fn or_chain(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [only] => only.clone(),
        [first, rest @ ..] => format!("OR ({first}) ({})", or_chain(rest)),
    }
}

/// What running planned actions did.
#[derive(Debug, Default)]
pub struct Executed {
    /// UIDs that left the INBOX.
    pub moved: HashSet<u32>,
    pub errors: Vec<String>,
}

/// Applies planned actions to messages in the INBOX: flags first, then one
/// targeted UID MOVE per destination. A failure leaves those messages where
/// they are and is reported in `errors`.
pub async fn execute<S: Stream>(session: &mut Session<S>, planned: &[(u32, Plan)]) -> Executed {
    let mut done = Executed::default();
    let with = |pick: fn(&Plan) -> bool| -> Vec<u32> {
        planned.iter().filter(|(_, p)| pick(p)).map(|(uid, _)| *uid).collect()
    };
    for (flag, uids) in [("seen", with(|p| p.mark_read)), ("flagged", with(|p| p.flag))] {
        if uids.is_empty() {
            continue;
        }
        if let Err(e) = imap::set_flag_on(session, INBOX, &uids, flag, true).await {
            done.errors.push(format!("could not set {flag}: {e}"));
        }
    }
    let mut targets: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut junk: Vec<u32> = Vec::new();
    for (uid, p) in planned {
        match &p.destination {
            Some(Destination::Folder(folder)) if folder != INBOX => targets.entry(folder.clone()).or_default().push(*uid),
            Some(Destination::Junk) => junk.push(*uid),
            _ => {}
        }
    }
    if !junk.is_empty() {
        match imap::list_folders(session).await {
            Ok(folders) => match folders.into_iter().find(|f| f.role.as_deref() == Some("junk") && f.selectable) {
                Some(folder) => targets.entry(folder.path).or_default().extend(junk),
                None => done.errors.push("the account has no Junk folder".into()),
            },
            Err(e) => done.errors.push(format!("could not find the Junk folder: {e}")),
        }
    }
    for (folder, uids) in targets {
        match imap::move_messages_on(session, INBOX, &uids, &folder).await {
            Ok(()) => done.moved.extend(uids),
            Err(e) => done.errors.push(format!("could not move to {folder}: {e}")),
        }
    }
    done
}

/// Runs the rules on freshly arrived INBOX messages. Returns the messages
/// that are still in the INBOX afterwards (the ones to notify about) and any
/// problems. Never fails: an unreadable envelope or refused move leaves the
/// message in the INBOX.
pub async fn apply_new<S: Stream>(
    session: &mut Session<S>,
    rules: &[Rule],
    fresh: Vec<NewMessage>,
) -> (Vec<NewMessage>, Vec<String>) {
    if rules.is_empty() || fresh.is_empty() {
        return (fresh, Vec::new());
    }
    let uids: Vec<u32> = fresh.iter().map(|m| m.uid).collect();
    let facts = match imap::fetch_rule_facts(session, &uids).await {
        Ok(facts) => facts,
        Err(e) => return (fresh, vec![format!("could not read the new messages: {e}")]),
    };
    let planned: Vec<(u32, Plan)> = fresh
        .iter()
        .filter_map(|m| facts.get(&m.uid).map(|f| (m.uid, plan(rules, f))))
        .filter(|(_, p)| !p.is_empty())
        .collect();
    if planned.is_empty() {
        return (fresh, Vec::new());
    }
    let done = execute(session, &planned).await;
    let remaining = fresh.into_iter().filter(|m| !done.moved.contains(&m.uid)).collect();
    (remaining, done.errors)
}

/// The result of running one rule on the current INBOX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    /// Messages that matched the rule.
    pub matched: u32,
    /// Matched messages that were moved out of the INBOX.
    pub moved: u32,
}

/// Runs one rule (even a disabled one) on the messages already in the INBOX.
pub async fn apply_now(session: &mut imap::ImapSession, rule: &Rule) -> AppResult<ApplyResult> {
    let mut candidates = imap::search_uids(session, INBOX, &search_criteria(rule)).await?;
    candidates.truncate(APPLY_NOW_LIMIT);
    let facts = imap::fetch_rule_facts(session, &candidates).await?;
    let single = Rule { enabled: true, ..rule.clone() };
    let planned: Vec<(u32, Plan)> = candidates
        .iter()
        .filter_map(|uid| facts.get(uid).filter(|f| rule_matches(&single, f)).map(|f| (*uid, plan(std::slice::from_ref(&single), f))))
        .collect();
    let matched = planned.len() as u32;
    let to_apply: Vec<(u32, Plan)> = planned.into_iter().filter(|(_, p)| !p.is_empty()).collect();
    if to_apply.is_empty() {
        return Ok(ApplyResult { matched, moved: 0 });
    }
    let done = execute(session, &to_apply).await;
    if done.moved.is_empty() && !done.errors.is_empty() {
        return Err(AppError::Imap(done.errors.join("; ")));
    }
    Ok(ApplyResult { matched, moved: done.moved.len() as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("mindy-rules-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn addr(name: Option<&str>, email: &str) -> Address {
        Address { name: name.map(Into::into), email: email.into() }
    }

    fn facts() -> Facts {
        Facts {
            from: vec![addr(Some("Bob Builder"), "Bob@Example.com")],
            to: vec![addr(None, "me@mindy.test")],
            subject: "Weekly Report".into(),
        }
    }

    fn cond(field: Field, op: Op, value: &str) -> Condition {
        Condition { field, op, value: value.into() }
    }

    fn rule(name: &str, conditions: Vec<Condition>, actions: Vec<Action>) -> Rule {
        Rule {
            id: String::new(),
            account_id: "a".into(),
            enabled: true,
            name: name.into(),
            conditions,
            match_mode: MatchMode::All,
            actions,
            stop_processing: false,
        }
    }

    fn mv(folder: &str) -> Action {
        Action::Move { folder: folder.into() }
    }

    #[test]
    fn contains_and_equals_ignore_case_and_equals_needs_the_whole_value() {
        let f = facts();
        let m = |c: Condition| rule_matches(&rule("r", vec![c], vec![Action::Flag]), &f);
        assert!(m(cond(Field::From, Op::Contains, "BOB@example")));
        assert!(m(cond(Field::From, Op::Equals, "bob@EXAMPLE.com")));
        assert!(m(cond(Field::From, Op::Equals, "bob builder")), "the display name counts too");
        assert!(!m(cond(Field::From, Op::Equals, "bob@example")));
        assert!(m(cond(Field::To, Op::Contains, "mindy")));
        assert!(!m(cond(Field::To, Op::Contains, "bob")));
        assert!(m(cond(Field::Subject, Op::Contains, "weekly")));
        assert!(m(cond(Field::Subject, Op::Equals, "  weekly report ")));
        assert!(!m(cond(Field::Subject, Op::Equals, "weekly")));
    }

    #[test]
    fn all_needs_every_condition_and_any_needs_one() {
        let f = facts();
        let conditions = vec![cond(Field::From, Op::Contains, "bob"), cond(Field::Subject, Op::Contains, "invoice")];
        let mut r = rule("r", conditions, vec![Action::Flag]);
        assert!(!rule_matches(&r, &f));
        r.match_mode = MatchMode::Any;
        assert!(rule_matches(&r, &f));
        r.conditions = vec![cond(Field::From, Op::Contains, "zed")];
        assert!(!rule_matches(&r, &f));
        r.conditions.clear();
        assert!(!rule_matches(&r, &f), "no conditions never match");
    }

    #[test]
    fn rules_run_in_order_and_the_first_move_wins() {
        let f = facts();
        let a = rule("a", vec![cond(Field::From, Op::Contains, "bob")], vec![Action::MarkRead, mv("Bob")]);
        let b = rule("b", vec![cond(Field::Subject, Op::Contains, "report")], vec![Action::Flag, mv("Reports")]);
        let got = plan(&[a.clone(), b.clone()], &f);
        assert_eq!(got, Plan { mark_read: true, flag: false, destination: Some(Destination::Folder("Bob".into())) });
        // Order matters: reversed, the other rule decides.
        let got = plan(&[b, a], &f);
        assert_eq!(got, Plan { mark_read: false, flag: true, destination: Some(Destination::Folder("Reports".into())) });
    }

    #[test]
    fn stop_processing_ends_the_list_and_disabled_rules_are_skipped() {
        let f = facts();
        let mut first = rule("first", vec![cond(Field::From, Op::Contains, "bob")], vec![Action::MarkRead]);
        let second = rule("second", vec![cond(Field::From, Op::Contains, "bob")], vec![Action::Flag]);
        assert_eq!(plan(&[first.clone(), second.clone()], &f), Plan { mark_read: true, flag: true, destination: None });
        first.stop_processing = true;
        assert_eq!(plan(&[first.clone(), second.clone()], &f), Plan { mark_read: true, flag: false, destination: None });
        first.enabled = false;
        assert_eq!(plan(&[first, second], &f), Plan { mark_read: false, flag: true, destination: None });
    }

    #[test]
    fn junk_is_a_destination_and_nothing_matching_is_an_empty_plan() {
        let f = facts();
        let junk = rule("j", vec![cond(Field::Subject, Op::Contains, "report")], vec![Action::Junk, mv("Later")]);
        assert_eq!(plan(&[junk], &f).destination, Some(Destination::Junk));
        let none = rule("n", vec![cond(Field::Subject, Op::Contains, "zzz")], vec![Action::Flag]);
        assert!(plan(&[none], &f).is_empty());
    }

    #[test]
    fn rules_serialize_with_the_documented_shape() {
        let mut r = rule("Bob", vec![cond(Field::From, Op::Contains, "bob@x.com")], vec![mv("Bob"), Action::MarkRead]);
        r.stop_processing = true;
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": "", "accountId": "a", "enabled": true, "name": "Bob",
                "conditions": [{"field": "from", "op": "contains", "value": "bob@x.com"}],
                "match": "all",
                "actions": [{"type": "move", "folder": "Bob"}, {"type": "markRead"}],
                "stopProcessing": true
            })
        );
        assert_eq!(serde_json::from_value::<Rule>(json).unwrap(), r);
    }

    #[test]
    fn criteria_quote_values_and_nest_or_for_any() {
        let mut r = rule(
            "r",
            vec![cond(Field::From, Op::Contains, "a\"b"), cond(Field::To, Op::Equals, "me"), cond(Field::Subject, Op::Contains, "hi")],
            vec![Action::Flag],
        );
        assert_eq!(search_criteria(&r), "CHARSET UTF-8 FROM \"a\\\"b\" TO \"me\" SUBJECT \"hi\"");
        r.match_mode = MatchMode::Any;
        assert_eq!(
            search_criteria(&r),
            "CHARSET UTF-8 OR (FROM \"a\\\"b\") (OR (TO \"me\") (SUBJECT \"hi\"))"
        );
        r.conditions.truncate(1);
        assert_eq!(search_criteria(&r), "CHARSET UTF-8 FROM \"a\\\"b\"");
    }

    #[test]
    fn saved_rules_round_trip_keep_order_and_are_account_scoped() {
        let dir = TempDir::new();
        let store = RuleStore::new(&dir.0);
        let r = |name: &str, account: &str| Rule {
            account_id: account.into(),
            ..rule(name, vec![cond(Field::From, Op::Contains, " bob ")], vec![mv(" Bob ")])
        };
        let one = store.save(r("one", "a")).unwrap();
        let two = store.save(r("two", "a")).unwrap();
        let other = store.save(r("other", "b")).unwrap();
        assert!(!one.id.is_empty() && one.id != two.id);
        assert_eq!(one.conditions[0].value, "bob", "values are trimmed");
        assert_eq!(one.actions, vec![mv("Bob")]);

        let again = RuleStore::new(&dir.0);
        assert_eq!(again.list("a").unwrap(), vec![one.clone(), two.clone()]);
        assert_eq!(again.list("b").unwrap(), vec![other.clone()]);
        assert_eq!(again.find(&other.id).unwrap(), other);

        let reordered = again.reorder("a", &[two.id.clone(), one.id.clone()]).unwrap();
        assert_eq!(reordered, vec![two.clone(), one.clone()]);
        assert_eq!(RuleStore::new(&dir.0).list("a").unwrap(), vec![two.clone(), one.clone()]);

        let mut off = two.clone();
        off.enabled = false;
        store.save(off).unwrap();
        assert_eq!(store.enabled("a").unwrap(), vec![one.clone()]);

        store.delete("a", &one.id).unwrap();
        assert_eq!(store.list("a").unwrap().len(), 1);
        store.forget_account("a").unwrap();
        assert!(store.list("a").unwrap().is_empty());
        assert_eq!(store.list("b").unwrap(), vec![other]);
        let names: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names, vec![FILE_NAME.to_string()], "no temporary file is left behind");
    }

    #[test]
    fn rejected_input_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = RuleStore::new(&dir.0);
        let good = store.save(rule("good", vec![cond(Field::From, Op::Contains, "bob")], vec![mv("Bob")])).unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();

        let base = || rule("x", vec![cond(Field::From, Op::Contains, "bob")], vec![mv("Bob")]);
        let mut cases: Vec<Rule> = Vec::new();
        cases.push(Rule { name: "  ".into(), ..base() });
        cases.push(Rule { account_id: "".into(), ..base() });
        cases.push(Rule { conditions: vec![], ..base() });
        cases.push(Rule { conditions: vec![cond(Field::From, Op::Contains, "  ")], ..base() });
        cases.push(Rule { conditions: vec![cond(Field::From, Op::Contains, "a\r\nb")], ..base() });
        cases.push(Rule { actions: vec![], ..base() });
        cases.push(Rule { actions: vec![mv(" ")], ..base() });
        cases.push(Rule { id: "missing".into(), ..base() });
        cases.push(Rule { id: good.id.clone(), account_id: "other".into(), ..base() });
        for case in cases {
            assert!(store.save(case.clone()).is_err(), "{case:?}");
            assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
        }
        assert!(store.delete("other", &good.id).is_err());
        assert!(store.reorder("a", &["nope".into()]).is_err());
        assert!(store.reorder("a", &[good.id.clone(), good.id.clone()]).is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
        assert_eq!(store.list("a").unwrap(), vec![good]);
    }

    #[test]
    fn a_corrupt_file_is_an_error_not_an_empty_list() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join(FILE_NAME), b"{nope").unwrap();
        let err = RuleStore::new(&dir.0).list("a").unwrap_err();
        assert!(err.to_string().contains("rules.json is unreadable"));
    }
}

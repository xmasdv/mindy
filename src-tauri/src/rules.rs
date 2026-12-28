//! Mail rules: "when a message matches these conditions, do these actions".
//!
//! Rules are entered by the user and kept per account in `rules.json` in the
//! app config directory (no message data is stored). They run inside Mindy:
//! on new INBOX mail (see `watch.rs`) and on demand for the current INBOX.
//! Evaluation ([`plan`]) is pure; the IMAP part only uses guarded, targeted
//! operations (UID MOVE / UID STORE) and never a mailbox-wide EXPUNGE.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_imap::Session;
use serde::{Deserialize, Serialize};

use crate::error::invalid as invalid_code;
use crate::error::{AppError, AppResult, Cause};
use crate::forget::ForgetAccount;
use crate::imap;
use crate::imap::{Capabilities, Stream};
use crate::message_ref::FolderRef;
use crate::model::{Address, MessageFlag, SpecialRole};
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
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleField"))]
pub enum Field {
    From,
    To,
    Subject,
    /// The mailbox address of a sender, compared as a whole (never the display
    /// name). The quick "create rule" dialog uses it.
    FromAddress,
    /// The same for the recipients.
    ToAddress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleOp"))]
pub enum Op {
    Contains,
    Equals,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleMatch"))]
pub enum MatchMode {
    All,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleCondition"))]
pub struct Condition {
    pub field: Field,
    pub op: Op,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleAction"))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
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
        Field::FromAddress => facts.from.iter().map(|a| a.email.as_str()).collect(),
        Field::ToAddress => facts.to.iter().map(|a| a.email.as_str()).collect(),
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

/// Case-insensitive; `equals` ignores surrounding spaces. The address fields
/// always mean "is exactly this address", whatever `op` says.
fn condition_matches(condition: &Condition, facts: &Facts) -> bool {
    let wanted = condition.value.trim().to_lowercase();
    let exact = matches!(condition.field, Field::FromAddress | Field::ToAddress);
    candidates(condition.field, facts)
        .into_iter()
        .any(|text| match condition.op {
            Op::Contains if !exact => text.to_lowercase().contains(&wanted),
            _ => text.trim().to_lowercase() == wanted,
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
                    plan.destination
                        .get_or_insert_with(|| Destination::Folder(folder.clone()));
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
    let invalid = |code: &'static str, m: &str| Err(AppError::rejected(code, m));
    let text_ok = |s: &str| {
        !s.is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control)
    };
    let mut rule = rule.clone();
    rule.name = rule.name.trim().to_string();
    if rule.account_id.trim().is_empty() {
        return invalid(invalid_code::RULE_ACCOUNT, "A rule needs an account");
    }
    if rule.name.is_empty()
        || rule.name.chars().count() > 100
        || rule.name.chars().any(char::is_control)
    {
        return invalid(
            invalid_code::RULE_NAME,
            "Give the rule a name (up to 100 characters)",
        );
    }
    if rule.conditions.is_empty() || rule.conditions.len() > MAX_ITEMS {
        return invalid(
            invalid_code::RULE_CONDITIONS,
            "A rule needs between 1 and 10 conditions",
        );
    }
    for c in &mut rule.conditions {
        c.value = c.value.trim().to_string();
        if !text_ok(&c.value) {
            return invalid(
                invalid_code::RULE_CONDITION_VALUE,
                "Every condition needs a value (up to 256 characters)",
            );
        }
    }
    if rule.actions.is_empty() || rule.actions.len() > MAX_ITEMS {
        return invalid(
            invalid_code::RULE_ACTIONS,
            "A rule needs between 1 and 10 actions",
        );
    }
    for a in &mut rule.actions {
        if let Action::Move { folder } = a {
            *folder = folder.trim().to_string();
            if !text_ok(folder) {
                return invalid(
                    invalid_code::RULE_MOVE_FOLDER,
                    "Choose the folder to move to",
                );
            }
        }
    }
    Ok(rule)
}

/// What went wrong in a rule run or with a rule in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleProblemKind"))]
pub enum ProblemKind {
    /// A flag could not be set (`detail` = the flag).
    SetFlag,
    /// The account has no Junk folder.
    NoJunkFolder,
    /// The folders could not be listed to find the Junk folder.
    FindJunkFolder,
    /// Messages could not be moved (`detail` = the target folder).
    Move,
    /// Messages were copied to `detail` but only marked deleted in the INBOX.
    MarkedDeleted,
    /// The new messages could not be read.
    ReadNew,
    /// The server reported no UIDVALIDITY, so nothing was applied.
    NoUidValidity,
    /// A rule in the file cannot be read.
    Unreadable,
    /// A rule in the file has no id.
    NoId,
    /// Another rule in the file has the same id.
    DuplicateId,
    /// A rule in the file fails validation (`detail` = the invalid code).
    Invalid,
}

/// A problem as typed data: a kind, an optional code or identifier and, when a
/// server or network failure caused it, that failure's kind and code. The
/// interface words it (`src/lib/errors.ts`); no sentence travels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RuleProblem"))]
pub struct Problem {
    pub kind: ProblemKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    pub cause: Option<Cause>,
}

impl Problem {
    pub fn new(kind: ProblemKind) -> Self {
        Self {
            kind,
            detail: None,
            cause: None,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn caused_by(mut self, error: &AppError) -> Self {
        self.cause = Some(Cause::of(error));
        self
    }
}

/// The log form of a problem: its codes, like the interface gets them.
impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = serde_json::to_value(self.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        write!(f, "{kind}")?;
        if let Some(detail) = &self.detail {
            write!(f, " {detail}")?;
        }
        if let Some(cause) = &self.cause {
            write!(f, " ({:?}", cause.kind)?;
            if let Some(code) = &cause.detail {
                write!(f, " {code}")?;
            }
            write!(f, ")")?;
        }
        Ok(())
    }
}

/// A rule in `rules.json` that Mindy does not run because it is malformed.
/// It stays in the file untouched (until the user deletes or fixes it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct InvalidRule {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub reason: Problem,
}

/// An account's rules as listed to the user: the usable ones in running order
/// and the ones that are skipped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub struct RuleList {
    pub rules: Vec<Rule>,
    pub invalid: Vec<InvalidRule>,
}

/// One rule of the file: usable, or kept verbatim because it is not.
#[derive(Debug, Clone)]
enum Entry {
    Valid(Rule),
    Invalid(InvalidRule, serde_json::Value),
}

impl Entry {
    fn id(&self) -> &str {
        match self {
            Entry::Valid(r) => &r.id,
            Entry::Invalid(i, _) => &i.id,
        }
    }

    fn account(&self) -> &str {
        match self {
            Entry::Valid(r) => &r.account_id,
            Entry::Invalid(i, _) => &i.account_id,
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum Out<'a> {
    Rule(&'a Rule),
    Raw(&'a serde_json::Value),
}

#[derive(Serialize)]
struct OutFile<'a> {
    rules: Vec<Out<'a>>,
}

/// Reads every rule of the file. A rule that cannot be read, fails
/// [`validate`] (empty values, unknown fields...), has no id or shares its id
/// with another rule is kept as [`Entry::Invalid`], so it is never run.
fn parse_entries(raw: &[u8]) -> AppResult<Vec<Entry>> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        rules: Vec<serde_json::Value>,
    }
    let file: File = serde_json::from_slice(raw)
        .map_err(|e| AppError::Storage(format!("{FILE_NAME} is unreadable: {e}")))?;
    let checked: Vec<(Result<Rule, Problem>, serde_json::Value)> = file
        .rules
        .into_iter()
        .map(|value| {
            let result = serde_json::from_value::<Rule>(value.clone())
                .map_err(|_| Problem::new(ProblemKind::Unreadable))
                .and_then(|rule| {
                    if rule.id.is_empty() {
                        return Err(Problem::new(ProblemKind::NoId));
                    }
                    // The normalized rule is the one that runs.
                    validate(&rule).map_err(|e| {
                        let problem = Problem::new(ProblemKind::Invalid);
                        match e.detail() {
                            Some(code) => problem.detail(code),
                            None => problem,
                        }
                    })
                });
            (result, value)
        })
        .collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    // Every persisted entry counts, usable or not: all that share an id are skipped.
    for (_, value) in &checked {
        if let Some(id) = value
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|id| !id.is_empty())
        {
            *counts.entry(id).or_default() += 1;
        }
    }
    let duplicated: HashSet<String> = counts
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(id, _)| id.to_string())
        .collect();
    Ok(checked
        .into_iter()
        .map(|(result, value)| {
            let shares_id = value
                .get("id")
                .and_then(|v| v.as_str())
                .is_some_and(|id| duplicated.contains(id));
            let result = match result {
                Ok(_) if shares_id => Err(Problem::new(ProblemKind::DuplicateId)),
                other => other,
            };
            match result {
                Ok(rule) => Entry::Valid(rule),
                Err(reason) => {
                    let text = |key: &str| {
                        value
                            .get(key)
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string()
                    };
                    let invalid = InvalidRule {
                        id: text("id"),
                        account_id: text("accountId"),
                        name: text("name"),
                        reason,
                    };
                    Entry::Invalid(invalid, value)
                }
            }
        })
        .collect())
}

fn rule_not_found() -> AppError {
    AppError::rejected(invalid_code::RULE_NOT_FOUND, "Rule not found")
}

/// All accounts' rules in one file; the order within an account is the order
/// the rules run in.
pub struct RuleStore {
    path: PathBuf,
    lock: Mutex<()>,
    /// One lock per account: rule evaluation and execution (the watcher's and
    /// "apply now") never overlap, so a message is handled once.
    runs: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl RuleStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            lock: Mutex::new(()),
            runs: Mutex::new(HashMap::new()),
        }
    }

    /// The lock that serializes running rules on one account's mailbox.
    pub fn account_lock(&self, account_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        crate::state::lock(&self.runs)
            .entry(account_id.to_string())
            .or_default()
            .clone()
    }

    fn read(&self) -> AppResult<Vec<Entry>> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(AppError::Storage(format!("{FILE_NAME} is unreadable: {e}"))),
        };
        parse_entries(&raw)
    }

    /// Writes the whole file; skipped rules are written back as they were read.
    fn write(&self, entries: &[Entry]) -> AppResult<()> {
        let rules = entries
            .iter()
            .map(|e| match e {
                Entry::Valid(r) => Out::Rule(r),
                Entry::Invalid(_, raw) => Out::Raw(raw),
            })
            .collect();
        let json = serde_json::to_vec_pretty(&OutFile { rules })
            .map_err(|e| AppError::Storage(e.to_string()))?;
        write_atomic(&self.path, &json)
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        crate::state::lock(&self.lock)
    }

    /// The usable rules of an account, in running order. Loading never writes the file.
    pub fn list(&self, account_id: &str) -> AppResult<Vec<Rule>> {
        Ok(self.list_all(account_id)?.rules)
    }

    /// The usable and the skipped rules of an account.
    pub fn list_all(&self, account_id: &str) -> AppResult<RuleList> {
        let _guard = self.guard();
        let mut list = RuleList {
            rules: Vec::new(),
            invalid: Vec::new(),
        };
        for entry in self.read()? {
            match entry {
                Entry::Valid(r) if r.account_id == account_id => list.rules.push(r),
                Entry::Invalid(i, _) if i.account_id == account_id => list.invalid.push(i),
                _ => {}
            }
        }
        Ok(list)
    }

    pub fn get(&self, account_id: &str, id: &str) -> AppResult<Rule> {
        self.list(account_id)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or_else(rule_not_found)
    }

    /// Finds a usable rule by id in any account.
    pub fn find(&self, id: &str) -> AppResult<Rule> {
        let _guard = self.guard();
        self.read()?
            .into_iter()
            .find_map(|e| match e {
                Entry::Valid(r) if r.id == id => Some(r),
                _ => None,
            })
            .ok_or_else(rule_not_found)
    }

    /// The enabled rules of an account, in running order.
    pub fn enabled(&self, account_id: &str) -> AppResult<Vec<Rule>> {
        Ok(self
            .list(account_id)?
            .into_iter()
            .filter(|r| r.enabled)
            .collect())
    }

    /// Adds a rule (empty id) at the end of its account's list, or replaces
    /// the rule with that id (fixing a skipped one). A rule never changes account.
    pub fn save(&self, rule: Rule) -> AppResult<Rule> {
        let mut rule = validate(&rule)?;
        let _guard = self.guard();
        let mut entries = self.read()?;
        if rule.id.is_empty() {
            if entries
                .iter()
                .filter(|e| e.account() == rule.account_id)
                .count()
                >= MAX_RULES
            {
                return Err(AppError::rejected(
                    invalid_code::RULE_LIMIT,
                    "Too many rules for this account",
                ));
            }
            rule.id = uuid::Uuid::new_v4().to_string();
            entries.push(Entry::Valid(rule.clone()));
        } else {
            let existing = entries
                .iter_mut()
                .find(|e| e.id() == rule.id && e.account() == rule.account_id)
                .ok_or_else(rule_not_found)?;
            *existing = Entry::Valid(rule.clone());
        }
        self.write(&entries)?;
        Ok(rule)
    }

    /// Returns true when `rule` already routes messages from `normalized_email`
    /// (lowercase) to Junk.
    pub fn is_block_rule_for(rule: &Rule, normalized_email: &str) -> bool {
        let has_junk = rule.actions.iter().any(|a| matches!(a, Action::Junk));
        if !has_junk {
            return false;
        }
        let matches_sender = |c: &Condition| {
            c.field == Field::FromAddress && c.value.trim().eq_ignore_ascii_case(normalized_email)
        };
        match rule.match_mode {
            MatchMode::All => rule.conditions.len() == 1 && matches_sender(&rule.conditions[0]),
            MatchMode::Any => rule.conditions.iter().any(matches_sender),
        }
    }

    /// Lowercase sender addresses that already have an enabled Junk block rule
    /// in `account_id`.
    pub fn blocked_senders(&self, account_id: &str) -> AppResult<HashSet<String>> {
        let rules = self.list(account_id)?;
        let mut out = HashSet::new();
        for rule in rules {
            if !rule.enabled || !rule.actions.iter().any(|a| matches!(a, Action::Junk)) {
                continue;
            }
            match rule.match_mode {
                MatchMode::All if rule.conditions.len() == 1 => {
                    if rule.conditions[0].field == Field::FromAddress {
                        out.insert(rule.conditions[0].value.trim().to_ascii_lowercase());
                    }
                }
                MatchMode::Any => {
                    for c in &rule.conditions {
                        if c.field == Field::FromAddress {
                            out.insert(c.value.trim().to_ascii_lowercase());
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// Creates a single deduplicated rule moving future mail from `sender_email`
    /// to Junk in `account_id`. If a matching rule already exists (even with
    /// different casing), it is reused (and re-enabled if disabled) so duplicate
    /// rules are never created. Returns `(rule, created)`.
    pub fn block_sender(&self, account_id: &str, sender_email: &str) -> AppResult<(Rule, bool)> {
        let email = sender_email.trim().to_ascii_lowercase();
        if email.is_empty()
            || !email.contains('@')
            || email.chars().count() > MAX_TEXT
            || email
                .chars()
                .any(|c| c.is_control() || c.is_ascii_whitespace())
        {
            return Err(AppError::rejected(
                invalid_code::RULE_CONDITION_VALUE,
                "Enter a valid sender email address",
            ));
        }
        let _guard = self.guard();
        let mut entries = self.read()?;
        for entry in &mut entries {
            if let Entry::Valid(existing) = entry
                && existing.account_id == account_id
                && Self::is_block_rule_for(existing, &email)
            {
                if !existing.enabled {
                    existing.enabled = true;
                    let updated = existing.clone();
                    self.write(&entries)?;
                    return Ok((updated, false));
                }
                return Ok((existing.clone(), false));
            }
        }
        if entries.iter().filter(|e| e.account() == account_id).count() >= MAX_RULES {
            return Err(AppError::rejected(
                invalid_code::RULE_LIMIT,
                "Too many rules for this account",
            ));
        }
        let mut name = format!("Block {email}");
        if name.chars().count() > 100 {
            name = name.chars().take(100).collect();
        }
        let mut rule = validate(&Rule {
            id: String::new(),
            account_id: account_id.to_string(),
            enabled: true,
            name,
            conditions: vec![Condition {
                field: Field::FromAddress,
                op: Op::Equals,
                value: email,
            }],
            match_mode: MatchMode::All,
            actions: vec![Action::Junk],
            stop_processing: true,
        })?;
        rule.id = uuid::Uuid::new_v4().to_string();
        entries.push(Entry::Valid(rule.clone()));
        self.write(&entries)?;
        Ok((rule, true))
    }

    pub fn delete(&self, account_id: &str, id: &str) -> AppResult<()> {
        let _guard = self.guard();
        let mut entries = self.read()?;
        let index = entries
            .iter()
            .position(|e| e.id() == id && e.account() == account_id)
            .ok_or_else(rule_not_found)?;
        entries.remove(index);
        self.write(&entries)
    }

    /// Puts an account's usable rules in the given order; `ids` must be
    /// exactly their ids. Skipped rules keep their place in the file.
    pub fn reorder(&self, account_id: &str, ids: &[String]) -> AppResult<Vec<Rule>> {
        let _guard = self.guard();
        let mut entries = self.read()?;
        let mut mine: BTreeMap<String, Rule> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Valid(r) if r.account_id == account_id => Some((r.id.clone(), r.clone())),
                _ => None,
            })
            .collect();
        let unique: HashSet<&String> = ids.iter().collect();
        if unique.len() != ids.len()
            || ids.len() != mine.len()
            || ids.iter().any(|id| !mine.contains_key(id))
        {
            return Err(AppError::rejected(
                invalid_code::RULE_ORDER,
                "The new order must list every rule once",
            ));
        }
        let mut ordered = ids.iter().map(|id| mine.remove(id).expect("checked above"));
        for slot in entries
            .iter_mut()
            .filter(|e| matches!(e, Entry::Valid(r) if r.account_id == account_id))
        {
            *slot = Entry::Valid(ordered.next().expect("same count"));
        }
        self.write(&entries)?;
        Ok(entries
            .into_iter()
            .filter_map(|e| match e {
                Entry::Valid(r) if r.account_id == account_id => Some(r),
                _ => None,
            })
            .collect())
    }

    pub fn forget_account(&self, account_id: &str) -> AppResult<()> {
        let _guard = self.guard();
        crate::state::lock(&self.runs).remove(account_id);
        let mut entries = self.read()?;
        let before = entries.len();
        entries.retain(|e| e.account() != account_id);
        if entries.len() != before {
            self.write(&entries)?;
        }
        Ok(())
    }
}

impl ForgetAccount for RuleStore {
    fn forget_account(&self, account_id: &str) -> AppResult<()> {
        RuleStore::forget_account(self, account_id)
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
                Field::FromAddress => "FROM",
                Field::ToAddress => "TO",
            };
            format!("{key} {}", imap::quote(&c.value))
        })
        .collect();
    let program = match rule.match_mode {
        MatchMode::All => parts.join(" "),
        MatchMode::Any => or_chain(&parts),
    };
    format!("CHARSET UTF-8 UNDELETED {program}")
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
    /// UIDs copied elsewhere and marked `\Deleted` in the INBOX, whose
    /// EXPUNGE failed: no longer wanted there, but not gone either.
    pub marked_deleted: HashSet<u32>,
    /// How many UIDs got a flag set.
    pub flagged: usize,
    pub problems: Vec<Problem>,
    /// The error behind the first problem that stopped an action, kept typed so
    /// a run where nothing worked can return it as it is.
    pub first_failure: Option<AppError>,
}

/// What a triage has changed so far, readable by whoever stops it (a timeout):
/// whether any mutation was started, and which UIDs are no longer in the INBOX.
#[derive(Debug, Default)]
pub struct Progress {
    mutated: std::sync::atomic::AtomicBool,
    gone: Mutex<HashSet<u32>>,
}

impl Progress {
    /// True once a flag change or move was started (it may or may not have completed).
    pub fn mutated(&self) -> bool {
        self.mutated.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// UIDs known to have left the INBOX (moved, or copied and marked deleted).
    pub fn gone(&self) -> HashSet<u32> {
        crate::state::lock(&self.gone).clone()
    }

    pub(crate) fn begin(&self) {
        self.mutated
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn record_gone(&self, uids: &[u32]) {
        crate::state::lock(&self.gone).extend(uids.iter().copied());
    }
}

/// What a rule run is bound to: the account, its lock and its special-folder
/// mapping. The watcher and "apply now" both build this from the account, so
/// the Junk action resolves the folder exactly as the interface does (manual
/// mapping > SPECIAL-USE > names), whichever path runs the rule.
pub struct RuleEnv<'a> {
    pub account_id: &'a str,
    /// The account's lock, shared by "apply now" and the watcher.
    pub lock: &'a tokio::sync::Mutex<()>,
    pub mapping: &'a crate::model::SpecialFolders,
}

impl RuleEnv<'_> {
    /// The INBOX at the UIDVALIDITY the UIDs were read under.
    fn inbox(&self, uid_validity: u32) -> FolderRef {
        FolderRef {
            account_id: self.account_id.to_string(),
            folder: INBOX.to_string(),
            uid_validity,
        }
    }
}

/// Applies planned actions to messages in the INBOX: flags first, then one
/// targeted UID MOVE per destination. Every mutation goes through
/// `select_bound`, which re-selects the INBOX and aborts unless its UIDVALIDITY
/// is still the one of `inbox`, the one the UIDs were read under. A failure
/// leaves those messages where they are and is reported in `problems`.
pub async fn execute<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    planned: &[(u32, Plan)],
    inbox: &FolderRef,
    progress: &Progress,
    mapping: &crate::model::SpecialFolders,
) -> Executed {
    let mut done = Executed::default();
    let with = |pick: fn(&Plan) -> bool| -> Vec<u32> {
        planned
            .iter()
            .filter(|(_, p)| pick(p))
            .map(|(uid, _)| *uid)
            .collect()
    };
    for (flag, uids) in [
        (MessageFlag::Seen, with(|p| p.mark_read)),
        (MessageFlag::Flagged, with(|p| p.flag)),
    ] {
        if uids.is_empty() {
            continue;
        }
        progress.begin();
        match imap::set_flag(session, inbox, &uids, flag, true).await {
            Ok(()) => done.flagged += uids.len(),
            Err(e) => {
                done.problems.push(
                    Problem::new(ProblemKind::SetFlag)
                        .detail(flag.code())
                        .caused_by(&e),
                );
                done.first_failure.get_or_insert(e);
            }
        }
    }
    let mut targets: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut junk: Vec<u32> = Vec::new();
    for (uid, p) in planned {
        match &p.destination {
            Some(Destination::Folder(folder)) if folder != INBOX => {
                targets.entry(folder.clone()).or_default().push(*uid)
            }
            Some(Destination::Junk) => junk.push(*uid),
            _ => {}
        }
    }
    if !junk.is_empty() {
        match imap::list_folders_mapped(session, caps, mapping).await {
            Ok(folders) => match imap::by_role(&folders, SpecialRole::Junk) {
                Some(folder) => targets.entry(folder.path.clone()).or_default().extend(junk),
                None => {
                    done.problems.push(Problem::new(ProblemKind::NoJunkFolder));
                    done.first_failure
                        .get_or_insert(AppError::SpecialFolderMissing(SpecialRole::Junk));
                }
            },
            Err(e) => {
                done.problems
                    .push(Problem::new(ProblemKind::FindJunkFolder).caused_by(&e));
                done.first_failure.get_or_insert(e);
            }
        }
    }
    for (folder, uids) in targets {
        progress.begin();
        let result =
            imap::move_messages(session, caps, inbox, &uids, &folder, imap::MovePolicy::Any).await;
        if matches!(result, Ok(_) | Err(imap::MoveError::MarkedDeleted(_))) {
            progress.record_gone(&uids);
        }
        match result {
            Ok(_) => done.moved.extend(uids),
            Err(imap::MoveError::MarkedDeleted(e)) => {
                done.problems.push(
                    Problem::new(ProblemKind::MarkedDeleted)
                        .detail(folder)
                        .caused_by(&e),
                );
                done.marked_deleted.extend(uids);
            }
            Err(imap::MoveError::Failed(e)) => {
                done.problems
                    .push(Problem::new(ProblemKind::Move).detail(folder).caused_by(&e));
                done.first_failure.get_or_insert(e);
            }
        }
    }
    done
}

/// Runs the rules on freshly arrived INBOX messages, which were read under
/// UIDVALIDITY `validity`. Returns the messages still in the INBOX afterwards
/// (the ones to notify about) and any problems. Evaluation and execution hold
/// the account's lock and read the envelopes again under it; a message that
/// has gone meanwhile is neither handled nor announced. `progress` records
/// what was changed, so a caller that gives up on the run (a timeout) knows
/// which messages were not touched. Never fails: an unreadable envelope, a
/// changed UIDVALIDITY or a refused move leaves the message in the INBOX. A
/// message copied but not expunged counts as handled (it is marked deleted).
pub async fn apply_new<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    env: &RuleEnv<'_>,
    rules: &[Rule],
    fresh: Vec<NewMessage>,
    validity: Option<u32>,
    progress: &Progress,
) -> (Vec<NewMessage>, Vec<Problem>) {
    if rules.is_empty() || fresh.is_empty() {
        return (fresh, Vec::new());
    }
    let Some(validity) = validity else {
        return (fresh, vec![Problem::new(ProblemKind::NoUidValidity)]);
    };
    let _guard = env.lock.lock().await;
    let uids: Vec<u32> = fresh.iter().map(|m| m.uid).collect();
    let facts = match imap::fetch_rule_facts(session, &uids).await {
        Ok(facts) => facts,
        Err(e) => {
            return (
                fresh,
                vec![Problem::new(ProblemKind::ReadNew).caused_by(&e)],
            );
        }
    };
    let fresh: Vec<NewMessage> = fresh
        .into_iter()
        .filter(|m| facts.contains_key(&m.uid))
        .collect();
    let planned: Vec<(u32, Plan)> = fresh
        .iter()
        .filter_map(|m| facts.get(&m.uid).map(|f| (m.uid, plan(rules, f))))
        .filter(|(_, p)| !p.is_empty())
        .collect();
    if planned.is_empty() {
        return (fresh, Vec::new());
    }
    let done = execute(
        session,
        caps,
        &planned,
        &env.inbox(validity),
        progress,
        env.mapping,
    )
    .await;
    let remaining = fresh
        .into_iter()
        .filter(|m| !done.moved.contains(&m.uid) && !done.marked_deleted.contains(&m.uid))
        .collect();
    (remaining, done.problems)
}

/// The result of running one rule on the current INBOX.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "ApplyRuleResult"))]
pub struct ApplyResult {
    /// Messages that matched the rule.
    pub matched: u32,
    /// Matched messages that were moved out of the INBOX.
    pub moved: u32,
    /// Matched messages copied elsewhere but only marked deleted in the INBOX.
    pub marked_deleted: u32,
    /// What went wrong for the rest (the run is partial when this is not empty).
    pub errors: Vec<Problem>,
}

/// Runs one rule (even a disabled one) on the messages already in the INBOX.
/// Holds the account's lock (shared with the watcher) from the SEARCH on.
/// Fails only when the rule matched messages and nothing it planned worked.
pub async fn apply_now<S: Stream>(
    session: &mut Session<S>,
    caps: &Capabilities,
    env: &RuleEnv<'_>,
    rule: &Rule,
) -> AppResult<ApplyResult> {
    let _guard = env.lock.lock().await;
    let (candidates, validity) =
        imap::search_uids(session, INBOX, &search_criteria(rule), APPLY_NOW_LIMIT).await?;
    let validity = validity.ok_or_else(|| {
        AppError::Imap("The server did not report UIDVALIDITY; the rule was not applied".into())
    })?;
    let facts = imap::fetch_rule_facts(session, &candidates).await?;
    let single = Rule {
        enabled: true,
        ..rule.clone()
    };
    let planned: Vec<(u32, Plan)> = candidates
        .iter()
        .filter_map(|uid| {
            facts
                .get(uid)
                .filter(|f| rule_matches(&single, f))
                .map(|f| (*uid, plan(std::slice::from_ref(&single), f)))
        })
        .collect();
    let matched = planned.len() as u32;
    let to_apply: Vec<(u32, Plan)> = planned.into_iter().filter(|(_, p)| !p.is_empty()).collect();
    if to_apply.is_empty() {
        return Ok(ApplyResult {
            matched,
            moved: 0,
            marked_deleted: 0,
            errors: Vec::new(),
        });
    }
    let done = execute(
        session,
        caps,
        &to_apply,
        &env.inbox(validity),
        &Progress::default(),
        env.mapping,
    )
    .await;
    if done.moved.is_empty() && done.marked_deleted.is_empty() && done.flagged == 0 {
        // Nothing worked: the first failure is the error, as typed as it was raised.
        if let Some(failure) = done.first_failure {
            return Err(failure);
        }
    }
    Ok(ApplyResult {
        matched,
        moved: done.moved.len() as u32,
        marked_deleted: done.marked_deleted.len() as u32,
        errors: done.problems,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use crate::trusted::SenderCheck;

    fn addr(name: Option<&str>, email: &str) -> Address {
        Address {
            name: name.map(Into::into),
            email: email.into(),
        }
    }

    fn facts() -> Facts {
        Facts {
            from: vec![addr(Some("Bob Builder"), "Bob@Example.com")],
            to: vec![addr(None, "me@mindy.test")],
            subject: "Weekly Report".into(),
        }
    }

    fn cond(field: Field, op: Op, value: &str) -> Condition {
        Condition {
            field,
            op,
            value: value.into(),
        }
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
        Action::Move {
            folder: folder.into(),
        }
    }

    #[test]
    fn contains_and_equals_ignore_case_and_equals_needs_the_whole_value() {
        let f = facts();
        let m = |c: Condition| rule_matches(&rule("r", vec![c], vec![Action::Flag]), &f);
        assert!(m(cond(Field::From, Op::Contains, "BOB@example")));
        assert!(m(cond(Field::From, Op::Equals, "bob@EXAMPLE.com")));
        assert!(
            m(cond(Field::From, Op::Equals, "bob builder")),
            "the display name counts too"
        );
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
        let conditions = vec![
            cond(Field::From, Op::Contains, "bob"),
            cond(Field::Subject, Op::Contains, "invoice"),
        ];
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
        let a = rule(
            "a",
            vec![cond(Field::From, Op::Contains, "bob")],
            vec![Action::MarkRead, mv("Bob")],
        );
        let b = rule(
            "b",
            vec![cond(Field::Subject, Op::Contains, "report")],
            vec![Action::Flag, mv("Reports")],
        );
        let got = plan(&[a.clone(), b.clone()], &f);
        assert_eq!(
            got,
            Plan {
                mark_read: true,
                flag: false,
                destination: Some(Destination::Folder("Bob".into()))
            }
        );
        // Order matters: reversed, the other rule decides.
        let got = plan(&[b, a], &f);
        assert_eq!(
            got,
            Plan {
                mark_read: false,
                flag: true,
                destination: Some(Destination::Folder("Reports".into()))
            }
        );
    }

    #[test]
    fn stop_processing_ends_the_list_and_disabled_rules_are_skipped() {
        let f = facts();
        let mut first = rule(
            "first",
            vec![cond(Field::From, Op::Contains, "bob")],
            vec![Action::MarkRead],
        );
        let second = rule(
            "second",
            vec![cond(Field::From, Op::Contains, "bob")],
            vec![Action::Flag],
        );
        assert_eq!(
            plan(&[first.clone(), second.clone()], &f),
            Plan {
                mark_read: true,
                flag: true,
                destination: None
            }
        );
        first.stop_processing = true;
        assert_eq!(
            plan(&[first.clone(), second.clone()], &f),
            Plan {
                mark_read: true,
                flag: false,
                destination: None
            }
        );
        first.enabled = false;
        assert_eq!(
            plan(&[first, second], &f),
            Plan {
                mark_read: false,
                flag: true,
                destination: None
            }
        );
    }

    #[test]
    fn junk_is_a_destination_and_nothing_matching_is_an_empty_plan() {
        let f = facts();
        let junk = rule(
            "j",
            vec![cond(Field::Subject, Op::Contains, "report")],
            vec![Action::Junk, mv("Later")],
        );
        assert_eq!(plan(&[junk], &f).destination, Some(Destination::Junk));
        let none = rule(
            "n",
            vec![cond(Field::Subject, Op::Contains, "zzz")],
            vec![Action::Flag],
        );
        assert!(plan(&[none], &f).is_empty());
    }

    #[test]
    fn rules_serialize_with_the_documented_shape() {
        let mut r = rule(
            "Bob",
            vec![cond(Field::From, Op::Contains, "bob@x.com")],
            vec![mv("Bob"), Action::MarkRead],
        );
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
            vec![
                cond(Field::From, Op::Contains, "a\"b"),
                cond(Field::To, Op::Equals, "me"),
                cond(Field::Subject, Op::Contains, "hi"),
            ],
            vec![Action::Flag],
        );
        assert_eq!(
            search_criteria(&r),
            "CHARSET UTF-8 UNDELETED FROM \"a\\\"b\" TO \"me\" SUBJECT \"hi\""
        );
        r.match_mode = MatchMode::Any;
        assert_eq!(
            search_criteria(&r),
            "CHARSET UTF-8 UNDELETED OR (FROM \"a\\\"b\") (OR (TO \"me\") (SUBJECT \"hi\"))"
        );
        r.conditions.truncate(1);
        assert_eq!(
            search_criteria(&r),
            "CHARSET UTF-8 UNDELETED FROM \"a\\\"b\""
        );
    }

    #[test]
    fn saved_rules_round_trip_keep_order_and_are_account_scoped() {
        let dir = TempDir::new();
        let store = RuleStore::new(&dir.0);
        let r = |name: &str, account: &str| Rule {
            account_id: account.into(),
            ..rule(
                name,
                vec![cond(Field::From, Op::Contains, " bob ")],
                vec![mv(" Bob ")],
            )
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

        let reordered = again
            .reorder("a", &[two.id.clone(), one.id.clone()])
            .unwrap();
        assert_eq!(reordered, vec![two.clone(), one.clone()]);
        assert_eq!(
            RuleStore::new(&dir.0).list("a").unwrap(),
            vec![two.clone(), one.clone()]
        );

        let mut off = two.clone();
        off.enabled = false;
        store.save(off).unwrap();
        assert_eq!(store.enabled("a").unwrap(), vec![one.clone()]);

        store.delete("a", &one.id).unwrap();
        assert_eq!(store.list("a").unwrap().len(), 1);
        store.forget_account("a").unwrap();
        assert!(store.list("a").unwrap().is_empty());
        assert_eq!(store.list("b").unwrap(), vec![other]);
        let names: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![FILE_NAME.to_string()],
            "no temporary file is left behind"
        );
    }

    #[test]
    fn rejected_input_leaves_the_file_unchanged() {
        let dir = TempDir::new();
        let store = RuleStore::new(&dir.0);
        let good = store
            .save(rule(
                "good",
                vec![cond(Field::From, Op::Contains, "bob")],
                vec![mv("Bob")],
            ))
            .unwrap();
        let before = std::fs::read(dir.0.join(FILE_NAME)).unwrap();

        let base = || {
            rule(
                "x",
                vec![cond(Field::From, Op::Contains, "bob")],
                vec![mv("Bob")],
            )
        };
        let cases: Vec<Rule> = vec![
            Rule {
                name: "  ".into(),
                ..base()
            },
            Rule {
                account_id: "".into(),
                ..base()
            },
            Rule {
                conditions: vec![],
                ..base()
            },
            Rule {
                conditions: vec![cond(Field::From, Op::Contains, "  ")],
                ..base()
            },
            Rule {
                conditions: vec![cond(Field::From, Op::Contains, "a\r\nb")],
                ..base()
            },
            Rule {
                actions: vec![],
                ..base()
            },
            Rule {
                actions: vec![mv(" ")],
                ..base()
            },
            Rule {
                id: "missing".into(),
                ..base()
            },
            Rule {
                id: good.id.clone(),
                account_id: "other".into(),
                ..base()
            },
        ];
        for case in cases {
            assert!(store.save(case.clone()).is_err(), "{case:?}");
            assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), before);
        }
        assert!(store.delete("other", &good.id).is_err());
        assert!(store.reorder("a", &["nope".into()]).is_err());
        assert!(
            store
                .reorder("a", &[good.id.clone(), good.id.clone()])
                .is_err()
        );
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

    // ---- running rules against a scripted IMAP server ----

    use crate::imap::{Capabilities, read_capabilities};
    use async_imap::Client;
    use std::collections::{BTreeSet, VecDeque};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    struct Server {
        inbox: Mutex<BTreeSet<u32>>,
        log: Mutex<Vec<String>>,
        /// UIDVALIDITY of successive SELECTs; the last one repeats.
        validities: Mutex<VecDeque<u32>>,
        caps: &'static str,
        fail_expunge: bool,
        fail_move: bool,
        /// Refuses flag STOREs other than \Deleted with a tagged NO.
        fail_store: bool,
        /// UIDs marked \Deleted (still in the INBOX until expunged).
        deleted: Mutex<BTreeSet<u32>>,
        /// (uid, display name, mailbox, host) of each message's sender.
        senders: Vec<(u32, Option<&'static str>, &'static str, &'static str)>,
    }

    impl Server {
        fn new(uids: &[u32], validities: &[u32], caps: &'static str) -> Server {
            Server {
                inbox: Mutex::new(uids.iter().copied().collect()),
                log: Mutex::new(Vec::new()),
                validities: Mutex::new(validities.iter().copied().collect()),
                caps,
                fail_expunge: false,
                fail_move: false,
                fail_store: false,
                deleted: Mutex::new(BTreeSet::new()),
                // 5 is Bob; 6 only has Bob's address as its display name.
                senders: vec![
                    (5, None, "bob", "ex.com"),
                    (6, Some("bob@ex.com"), "evil", "x.com"),
                ],
            }
        }

        fn count(&self, prefix: &str) -> usize {
            self.log
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.starts_with(prefix))
                .count()
        }

        fn mutations(&self) -> Vec<String> {
            let log = self.log.lock().unwrap();
            log.iter()
                .filter(|c| {
                    ["UID MOVE", "UID COPY", "UID STORE", "UID EXPUNGE"]
                        .iter()
                        .any(|p| c.starts_with(p))
                })
                .cloned()
                .collect()
        }

        fn inbox(&self) -> Vec<u32> {
            self.inbox.lock().unwrap().iter().copied().collect()
        }
    }

    async fn serve(io: DuplexStream, server: Arc<Server>) {
        let (read, mut write) = tokio::io::split(io);
        let mut read = BufReader::new(read);
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let (tag, command) = line.trim_end().split_once(' ').unwrap();
            server.log.lock().unwrap().push(command.to_string());
            let set = || -> Vec<u32> {
                command
                    .split(' ')
                    .nth(2)
                    .unwrap_or("")
                    .split(',')
                    .filter_map(|u| u.parse().ok())
                    .collect()
            };
            let response = if command == "CAPABILITY" {
                format!(
                    "* CAPABILITY IMAP4rev1 {}\r\n{tag} OK capability\r\n",
                    server.caps
                )
            } else if command.starts_with("SELECT ") {
                let validity = {
                    let mut queue = server.validities.lock().unwrap();
                    if queue.len() > 1 {
                        queue.pop_front().unwrap()
                    } else {
                        *queue.front().unwrap()
                    }
                };
                format!(
                    "* 2 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\n* OK [UIDNEXT 40] next\r\n{tag} OK [READ-WRITE] done\r\n"
                )
            } else if command.starts_with("UID SEARCH ") {
                let deleted = server.deleted.lock().unwrap().clone();
                let undeleted = command.contains("UNDELETED");
                let hits: String = server
                    .inbox()
                    .iter()
                    .filter(|u| !(undeleted && deleted.contains(u)))
                    .map(|u| format!(" {u}"))
                    .collect();
                format!("* SEARCH{hits}\r\n{tag} OK search\r\n")
            } else if command.starts_with("UID FETCH ") {
                let inbox = server.inbox();
                let deleted = server.deleted.lock().unwrap().clone();
                let mut out = String::new();
                for uid in set().into_iter().filter(|u| inbox.contains(u)) {
                    let (_, name, mailbox, host) = server
                        .senders
                        .iter()
                        .find(|s| s.0 == uid)
                        .copied()
                        .unwrap_or((uid, None, "anon", "ex.com"));
                    let name = name
                        .map(|n| format!("\"{n}\""))
                        .unwrap_or_else(|| "NIL".into());
                    let flags = if deleted.contains(&uid) {
                        " FLAGS (\\Deleted)"
                    } else {
                        ""
                    };
                    out.push_str(&format!(
                        "* {uid} FETCH (UID {uid}{flags} ENVELOPE (\"Mon, 1 Jan 2024 00:00:00 +0000\" \"Hi\" (({name} NIL \"{mailbox}\" \"{host}\")) NIL NIL NIL NIL NIL NIL NIL))\r\n"
                    ));
                }
                format!("{out}{tag} OK fetch\r\n")
            } else if command.starts_with("UID MOVE ") {
                if server.fail_move {
                    format!("{tag} NO [TRYCREATE] no such folder\r\n")
                } else {
                    for uid in set() {
                        server.inbox.lock().unwrap().remove(&uid);
                    }
                    format!("{tag} OK moved\r\n")
                }
            } else if command.starts_with("UID STORE ") {
                if command.contains("\\Deleted") {
                    server.deleted.lock().unwrap().extend(set());
                    format!("{tag} OK stored\r\n")
                } else if server.fail_store {
                    format!("{tag} NO [CANNOT] not allowed\r\n")
                } else {
                    format!("{tag} OK stored\r\n")
                }
            } else if command.starts_with("UID EXPUNGE ") {
                if server.fail_expunge {
                    format!("{tag} NO expunge failed\r\n")
                } else {
                    for uid in set() {
                        server.inbox.lock().unwrap().remove(&uid);
                    }
                    format!("{tag} OK expunged\r\n")
                }
            } else if command.starts_with("LIST ") {
                format!(
                    "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura\"\r\n{tag} OK list\r\n"
                )
            } else if command == "LOGOUT" {
                format!("* BYE bye\r\n{tag} OK logout\r\n")
            } else {
                format!("{tag} OK done\r\n")
            };
            let _ = write.write_all(response.as_bytes()).await;
        }
    }

    /// Connects like the app does: signs in, then reads the capabilities once.
    async fn connect(
        server: &Arc<Server>,
    ) -> (
        Session<DuplexStream>,
        Capabilities,
        tokio::task::JoinHandle<()>,
    ) {
        let (client, io) = tokio::io::duplex(65536);
        let handle = tokio::spawn(serve(io, server.clone()));
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let caps = read_capabilities(&mut session).await.unwrap();
        (session, caps, handle)
    }

    fn message(uid: u32) -> NewMessage {
        NewMessage {
            uid,
            from: "x".into(),
            email: String::new(),
            check: SenderCheck::unverified(false),
            subject: "Hi".into(),
            preview: String::new(),
            uid_validity: None,
        }
    }

    fn bob_rule(actions: Vec<Action>) -> Rule {
        Rule {
            id: "r1".into(),
            ..rule(
                "Bob",
                vec![cond(Field::FromAddress, Op::Equals, "bob@ex.com")],
                actions,
            )
        }
    }

    fn lock() -> tokio::sync::Mutex<()> {
        tokio::sync::Mutex::new(())
    }

    /// "Apply now" with the default (automatic) special-folder mapping.
    async fn now<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        rule: &Rule,
    ) -> AppResult<ApplyResult> {
        apply_now(
            session,
            caps,
            &RuleEnv {
                account_id: "a",
                lock: &lock(),
                mapping: &Default::default(),
            },
            rule,
        )
        .await
    }

    /// The watcher's path: rules on new mail with the account's mapping.
    async fn new_mail_mapped<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        rules: &[Rule],
        fresh: Vec<NewMessage>,
        validity: Option<u32>,
        progress: &Progress,
        mapping: &crate::model::SpecialFolders,
    ) -> (Vec<NewMessage>, Vec<Problem>) {
        apply_new(
            session,
            caps,
            &RuleEnv {
                account_id: "a",
                lock: &lock(),
                mapping,
            },
            rules,
            fresh,
            validity,
            progress,
        )
        .await
    }

    async fn new_mail<S: Stream>(
        session: &mut Session<S>,
        caps: &Capabilities,
        rules: &[Rule],
        fresh: Vec<NewMessage>,
        validity: Option<u32>,
        progress: &Progress,
    ) -> (Vec<NewMessage>, Vec<Problem>) {
        new_mail_mapped(
            session,
            caps,
            rules,
            fresh,
            validity,
            progress,
            &Default::default(),
        )
        .await
    }

    #[test]
    fn address_fields_match_the_mailbox_address_exactly_never_the_display_name() {
        let r = |field: Field, op: Op, value: &str| {
            rule("r", vec![cond(field, op, value)], vec![Action::Flag])
        };
        let lookalike = Facts {
            from: vec![addr(Some("bob@ex.com"), "evil@x.com")],
            to: vec![addr(Some("me@mindy.test"), "other@x.com")],
            subject: String::new(),
        };
        let real = Facts {
            from: vec![addr(Some("Someone"), " Bob@Ex.com ")],
            to: vec![addr(None, "ME@mindy.test")],
            subject: String::new(),
        };
        for op in [Op::Equals, Op::Contains] {
            assert!(!rule_matches(
                &r(Field::FromAddress, op, "bob@ex.com"),
                &lookalike
            ));
            assert!(!rule_matches(
                &r(Field::ToAddress, op, "me@mindy.test"),
                &lookalike
            ));
            assert!(rule_matches(
                &r(Field::FromAddress, op, "BOB@ex.com"),
                &real
            ));
            assert!(rule_matches(
                &r(Field::ToAddress, op, "me@mindy.test"),
                &real
            ));
            assert!(
                !rule_matches(&r(Field::FromAddress, op, "bob@ex"), &real),
                "a part of the address is not the address"
            );
        }
        // The older sender condition keeps its meaning (the display name counts).
        assert!(rule_matches(
            &r(Field::From, Op::Equals, "bob@ex.com"),
            &lookalike
        ));
    }

    #[test]
    fn rules_saved_before_the_address_fields_still_load_and_the_new_fields_serialize() {
        let old: Rule = serde_json::from_str(
            r#"{"id":"x","accountId":"a","name":"n","conditions":[{"field":"from","op":"equals","value":"bob@ex.com"}],"match":"all","actions":[{"type":"markRead"}]}"#,
        )
        .unwrap();
        assert_eq!(old.conditions[0].field, Field::From);
        let json = serde_json::to_value(cond(Field::ToAddress, Op::Equals, "a@b.c")).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"field": "toAddress", "op": "equals", "value": "a@b.c"})
        );
        assert_eq!(
            search_criteria(&rule(
                "r",
                vec![cond(Field::FromAddress, Op::Equals, "a@b.c")],
                vec![Action::Flag]
            )),
            "CHARSET UTF-8 UNDELETED FROM \"a@b.c\""
        );
    }

    #[tokio::test]
    async fn the_junk_action_uses_the_manual_mapping_and_never_guesses_without_one() {
        let rule = bob_rule(vec![Action::Junk]);
        let mut mapping = crate::model::SpecialFolders::default();
        assert!(mapping.set(crate::model::SpecialRole::Junk, Some("Basura".into())));
        let server = Arc::new(Server::new(&[5], &[1], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let result = apply_now(
            &mut session,
            &caps,
            &RuleEnv {
                account_id: "a",
                lock: &lock(),
                mapping: &mapping,
            },
            &rule,
        )
        .await
        .unwrap();
        assert_eq!((result.matched, result.moved), (1, 1), "{result:?}");
        assert_eq!(server.mutations(), ["UID MOVE 5 \"Basura\""]);
        drop(session);
        handle.await.unwrap();
        // No Junk folder known and none mapped: the message stays where it is.
        let server = Arc::new(Server::new(&[5], &[1], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let result = now(&mut session, &caps, &rule).await;
        assert!(result.is_err(), "{result:?}");
        assert!(server.mutations().is_empty());
        assert_eq!(server.inbox(), [5]);
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn the_watcher_path_resolves_junk_with_the_manual_mapping_too() {
        // The same rule through the new-mail path: Junk is the folder the user mapped, never a default.
        let rule = bob_rule(vec![Action::Junk]);
        let mut mapping = crate::model::SpecialFolders::default();
        assert!(mapping.set(crate::model::SpecialRole::Junk, Some("Basura".into())));
        let server = Arc::new(Server::new(&[5], &[1], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let (remaining, errors) = new_mail_mapped(
            &mut session,
            &caps,
            std::slice::from_ref(&rule),
            vec![message(5)],
            Some(1),
            &Progress::default(),
            &mapping,
        )
        .await;
        assert!(
            remaining.is_empty() && errors.is_empty(),
            "{remaining:?} {errors:?}"
        );
        assert_eq!(server.mutations(), ["UID MOVE 5 \"Basura\""]);
        drop(session);
        handle.await.unwrap();
        // Without a mapping and without a Junk folder on the server nothing moves and the problem is reported.
        let server = Arc::new(Server::new(&[5], &[1], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let (remaining, errors) = new_mail(
            &mut session,
            &caps,
            &[rule],
            vec![message(5)],
            Some(1),
            &Progress::default(),
        )
        .await;
        assert_eq!(remaining.len(), 1);
        assert!(
            errors.iter().any(|e| e.kind == ProblemKind::NoJunkFolder),
            "{errors:?}"
        );
        assert!(server.mutations().is_empty());
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn a_uidvalidity_change_between_matching_and_moving_aborts_without_any_mutation() {
        // New mail was read under UIDVALIDITY 1; by the time the move would run the INBOX says 2.
        let server = Arc::new(Server::new(&[5], &[2], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let rule = bob_rule(vec![
            Action::MarkRead,
            Action::Move {
                folder: "Bob".into(),
            },
        ]);
        let (remaining, errors) = new_mail(
            &mut session,
            &caps,
            &[rule],
            vec![message(5)],
            Some(1),
            &Progress::default(),
        )
        .await;
        assert_eq!(
            remaining.iter().map(|m| m.uid).collect::<Vec<_>>(),
            [5],
            "it stays and is announced"
        );
        assert!(
            errors.iter().any(|e| e.kind == ProblemKind::Move
                && e.cause == Some(Cause::of(&AppError::StaleFolder))),
            "{errors:?}"
        );
        assert_eq!(server.mutations(), Vec::<String>::new());
        assert_eq!(server.inbox(), [5]);
        drop(session);
        handle.await.unwrap();

        // "Apply now": the SELECT that finds the UIDs says 1, the one before the move says 2.
        let server = Arc::new(Server::new(&[5], &[1, 2], "MOVE UIDPLUS"));
        let (mut session, caps, handle) = connect(&server).await;
        let rule = bob_rule(vec![
            Action::MarkRead,
            Action::Move {
                folder: "Bob".into(),
            },
        ]);
        let result = now(&mut session, &caps, &rule).await;
        assert!(matches!(result, Err(AppError::StaleFolder)), "{result:?}");
        assert_eq!(server.mutations(), Vec::<String>::new());
        assert_eq!(server.inbox(), [5]);
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn a_server_without_uidvalidity_gets_no_rule_mutations() {
        let server = Arc::new(Server::new(&[5], &[1], "MOVE"));
        let (mut session, caps, handle) = connect(&server).await;
        let rule = bob_rule(vec![Action::Move {
            folder: "Bob".into(),
        }]);
        let (remaining, errors) = new_mail(
            &mut session,
            &caps,
            &[rule],
            vec![message(5)],
            None,
            &Progress::default(),
        )
        .await;
        assert_eq!((remaining.len(), errors.len()), (1, 1));
        assert!(
            server
                .log
                .lock()
                .unwrap()
                .iter()
                .all(|c| !c.starts_with("UID ") && !c.starts_with("SELECT"))
        );
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn the_address_rule_moves_the_real_sender_and_not_the_display_name_lookalike() {
        let server = Arc::new(Server::new(&[5, 6], &[1], "MOVE"));
        let (mut session, caps, handle) = connect(&server).await;
        let result = now(
            &mut session,
            &caps,
            &bob_rule(vec![Action::Move {
                folder: "Bob".into(),
            }]),
        )
        .await
        .unwrap();
        assert_eq!(
            result,
            ApplyResult {
                matched: 1,
                moved: 1,
                marked_deleted: 0,
                errors: vec![]
            }
        );
        assert_eq!(server.inbox(), [6]);
        assert_eq!(server.mutations(), ["UID MOVE 5 \"Bob\""]);
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn apply_now_and_the_watcher_on_the_same_message_move_it_once() {
        let server = Arc::new(Server::new(&[5], &[1], "MOVE"));
        let store_dir = TempDir::new();
        let store = RuleStore::new(&store_dir.0);
        let guard = store.account_lock("a");
        assert!(
            Arc::ptr_eq(&guard, &store.account_lock("a"))
                && !Arc::ptr_eq(&guard, &store.account_lock("b"))
        );
        let (mut now_session, now_caps, h1) = connect(&server).await;
        let (mut watch_session, watch_caps, h2) = connect(&server).await;
        let rule = bob_rule(vec![Action::Move {
            folder: "Bob".into(),
        }]);
        let mapping = Default::default();
        let now_env = RuleEnv {
            account_id: "a",
            lock: &guard,
            mapping: &mapping,
        };
        let watch_env = RuleEnv {
            account_id: "a",
            lock: &guard,
            mapping: &mapping,
        };
        let progress = Progress::default();
        let (applied, (remaining, errors)) = tokio::join!(
            apply_now(&mut now_session, &now_caps, &now_env, &rule),
            apply_new(
                &mut watch_session,
                &watch_caps,
                &watch_env,
                std::slice::from_ref(&rule),
                vec![message(5)],
                Some(1),
                &progress
            ),
        );
        assert!(
            applied.is_ok() && errors.is_empty(),
            "{applied:?} {errors:?}"
        );
        assert_eq!(
            server.count("UID MOVE "),
            1,
            "{:?}",
            server.log.lock().unwrap()
        );
        assert!(server.inbox().is_empty());
        assert!(
            remaining.is_empty(),
            "a message that was moved is not announced"
        );
        drop((now_session, watch_session));
        h1.await.unwrap();
        h2.await.unwrap();
    }

    #[tokio::test]
    async fn a_failed_expunge_after_copy_and_store_is_reported_as_marked_deleted() {
        let server = Arc::new(Server {
            fail_expunge: true,
            ..Server::new(&[5], &[1], "UIDPLUS")
        });
        let (mut session, caps, handle) = connect(&server).await;
        let rule = bob_rule(vec![Action::Move {
            folder: "Bob".into(),
        }]);
        let result = now(&mut session, &caps, &rule).await.unwrap();
        assert_eq!(
            (result.matched, result.moved, result.marked_deleted),
            (1, 0, 1)
        );
        assert_eq!(result.errors.len(), 1);
        assert_eq!(
            result.errors[0].kind,
            ProblemKind::MarkedDeleted,
            "{:?}",
            result.errors
        );
        // The target folder is an identifier, never a sentence.
        assert!(result.errors[0].detail.is_some());
        assert_eq!(
            server.mutations(),
            [
                "UID COPY 5 \"Bob\"",
                "UID STORE 5 +FLAGS.SILENT (\\Deleted)",
                "UID EXPUNGE 5"
            ]
        );

        // The watcher neither announces it nor copies it again: it is \Deleted.
        let (remaining, errors) = new_mail(
            &mut session,
            &caps,
            std::slice::from_ref(&rule),
            vec![message(5)],
            Some(1),
            &Progress::default(),
        )
        .await;
        assert!(remaining.is_empty(), "{remaining:?}");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            server.count("UID COPY"),
            1,
            "no second COPY: {:?}",
            server.log.lock().unwrap()
        );
        assert_eq!(server.mutations().len(), 3);

        // Neither does running the rule again: the SEARCH excludes \Deleted messages.
        let again = now(&mut session, &caps, &rule).await.unwrap();
        assert_eq!(
            (again.matched, again.moved, again.marked_deleted),
            (0, 0, 0)
        );
        assert!(
            server
                .log
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("UID SEARCH") && c.contains("UNDELETED"))
        );
        assert_eq!(server.count("UID COPY"), 1);
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn a_refused_mark_read_is_reported_and_the_message_stays_announced() {
        let server = Arc::new(Server {
            fail_store: true,
            ..Server::new(&[5], &[1], "MOVE")
        });
        let (mut session, caps, handle) = connect(&server).await;
        let rule = bob_rule(vec![Action::MarkRead]);
        let progress = Progress::default();
        let (remaining, errors) = new_mail(
            &mut session,
            &caps,
            std::slice::from_ref(&rule),
            vec![message(5)],
            Some(1),
            &progress,
        )
        .await;
        assert_eq!(remaining.iter().map(|m| m.uid).collect::<Vec<_>>(), [5]);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, ProblemKind::SetFlag, "{errors:?}");
        assert_eq!(errors[0].detail.as_deref(), Some("seen"));
        assert!(progress.mutated() && progress.gone().is_empty());
        // "Apply now" fails when the only thing it planned was refused.
        assert!(now(&mut session, &caps, &rule).await.is_err());
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn progress_records_the_messages_that_left_the_inbox() {
        let server = Arc::new(Server::new(&[5, 6], &[1], "MOVE"));
        let (mut session, caps, handle) = connect(&server).await;
        let progress = Progress::default();
        assert!(!progress.mutated());
        let rule = bob_rule(vec![Action::Move {
            folder: "Bob".into(),
        }]);
        let (remaining, _) = new_mail(
            &mut session,
            &caps,
            &[rule],
            vec![message(5), message(6)],
            Some(1),
            &progress,
        )
        .await;
        assert_eq!(remaining.iter().map(|m| m.uid).collect::<Vec<_>>(), [6]);
        assert!(progress.mutated());
        assert_eq!(progress.gone(), HashSet::from([5]));
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn apply_now_reports_a_partial_success_and_fails_only_when_nothing_worked() {
        let server = Arc::new(Server {
            fail_move: true,
            ..Server::new(&[5], &[1], "MOVE")
        });
        let (mut session, caps, handle) = connect(&server).await;
        let both = bob_rule(vec![
            Action::MarkRead,
            Action::Move {
                folder: "Bob".into(),
            },
        ]);
        let result = now(&mut session, &caps, &both).await.unwrap();
        assert_eq!(
            (result.matched, result.moved, result.marked_deleted),
            (1, 0, 0)
        );
        assert_eq!(
            result.errors.len(),
            1,
            "the failed move is reported: {:?}",
            result.errors
        );
        let only_move = bob_rule(vec![Action::Move {
            folder: "Bob".into(),
        }]);
        assert!(now(&mut session, &caps, &only_move).await.is_err());
        drop(session);
        handle.await.unwrap();
    }

    #[tokio::test]
    async fn the_search_keeps_only_the_newest_uids_up_to_the_limit() {
        let all: Vec<u32> = (1..=30).collect();
        let server = Arc::new(Server::new(&all, &[7], "MOVE"));
        let (mut session, _caps, handle) = connect(&server).await;
        let (uids, validity) = imap::search_uids(&mut session, INBOX, "ALL", 3)
            .await
            .unwrap();
        assert_eq!((uids, validity), (vec![30, 29, 28], Some(7)));
        let (uids, _) = imap::search_uids(&mut session, INBOX, "ALL", 100)
            .await
            .unwrap();
        assert_eq!(uids.len(), 30);
        assert_eq!(uids[0], 30);
        drop(session);
        handle.await.unwrap();
    }

    fn rule_json(id: &str, value: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id, "accountId": "a", "enabled": true, "name": format!("rule {id}"),
            "conditions": [{"field": "from", "op": "contains", "value": value}],
            "match": "all", "actions": [{"type": "move", "folder": "Bob"}], "stopProcessing": false
        })
    }

    #[test]
    fn every_entry_sharing_an_id_is_skipped_even_when_only_one_of_them_is_usable() {
        let dir = TempDir::new();
        let raw = serde_json::to_vec_pretty(&serde_json::json!({"rules": [
            rule_json("dup", "x"),
            rule_json("dup", "  "),
            rule_json("ok", "y"),
        ]}))
        .unwrap();
        std::fs::write(dir.0.join(FILE_NAME), &raw).unwrap();
        let store = RuleStore::new(&dir.0);
        let listed = store.list_all("a").unwrap();
        assert_eq!(
            listed
                .rules
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["ok"]
        );
        assert_eq!(
            listed
                .invalid
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["dup", "dup"]
        );
        assert!(store.enabled("a").unwrap().iter().all(|r| r.id != "dup"));
        assert!(store.find("dup").is_err());
        assert_eq!(std::fs::read(dir.0.join(FILE_NAME)).unwrap(), raw);
    }

    #[test]
    fn the_rule_that_runs_is_the_normalized_one() {
        let dir = TempDir::new();
        let mut padded = rule_json("n", "  bob  ");
        padded["name"] = "  Spacey  ".into();
        padded["actions"][0]["folder"] = "  Bob  ".into();
        std::fs::write(
            dir.0.join(FILE_NAME),
            serde_json::to_vec(&serde_json::json!({"rules": [padded]})).unwrap(),
        )
        .unwrap();
        let store = RuleStore::new(&dir.0);
        let rules = store.enabled("a").unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "Spacey");
        assert_eq!(rules[0].conditions[0].value, "bob");
        assert_eq!(rules[0].actions, vec![mv("Bob")]);
        assert_eq!(store.find("n").unwrap(), rules[0]);
    }

    #[test]
    fn invalid_persisted_rules_are_listed_but_never_run_and_the_file_is_not_touched() {
        let dir = TempDir::new();
        let mut unknown_field = rule_json("u", "bob");
        unknown_field["conditions"][0]["field"] = "cc".into();
        let mut no_id = rule_json("", "bob");
        no_id["name"] = "no id".into();
        let raw = serde_json::to_vec_pretty(&serde_json::json!({"rules": [
            rule_json("good", "bob"),
            rule_json("empty", "  "),
            unknown_field,
            rule_json("dup", "x"),
            rule_json("dup", "y"),
            no_id,
        ]}))
        .unwrap();
        std::fs::write(dir.0.join(FILE_NAME), &raw).unwrap();
        let store = RuleStore::new(&dir.0);

        let listed = store.list_all("a").unwrap();
        assert_eq!(
            listed
                .rules
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["good"]
        );
        let invalid: Vec<(&str, &str)> = listed
            .invalid
            .iter()
            .map(|i| (i.id.as_str(), i.name.as_str()))
            .collect();
        assert_eq!(
            invalid,
            [
                ("empty", "rule empty"),
                ("u", "rule u"),
                ("dup", "rule dup"),
                ("dup", "rule dup"),
                ("", "no id")
            ]
        );
        assert_eq!(listed.invalid[0].reason.kind, ProblemKind::Invalid);
        assert_eq!(
            listed.invalid[0].reason.detail.as_deref(),
            Some(invalid_code::RULE_CONDITION_VALUE)
        );
        assert_eq!(listed.invalid[1].reason.kind, ProblemKind::Unreadable);
        assert_eq!(listed.invalid[4].reason.kind, ProblemKind::NoId);
        assert!(
            listed.invalid[2].reason.kind == ProblemKind::DuplicateId,
            "{:?}",
            listed.invalid[2]
        );

        assert_eq!(
            store
                .enabled("a")
                .unwrap()
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["good"]
        );
        assert!(store.find("empty").is_err() && store.find("dup").is_err());
        assert!(store.get("a", "u").is_err());
        assert_eq!(
            std::fs::read(dir.0.join(FILE_NAME)).unwrap(),
            raw,
            "loading never rewrites the file"
        );

        // A later edit keeps the skipped rules as they were.
        store
            .save(rule(
                "new",
                vec![cond(Field::From, Op::Contains, "z")],
                vec![Action::Flag],
            ))
            .unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.0.join(FILE_NAME)).unwrap()).unwrap();
        let rules = written["rules"].as_array().unwrap();
        assert_eq!(rules.len(), 7);
        assert_eq!(rules[1]["conditions"][0]["value"], "  ");
        assert_eq!(rules[2]["conditions"][0]["field"], "cc");
    }

    #[test]
    fn forgetting_an_account_drops_its_in_memory_run_lock_only() {
        let dir = TempDir::new();
        let store = RuleStore::new(&dir.0);
        let _a = store.account_lock("a1");
        let _b = store.account_lock("a2");
        assert!(crate::state::lock(&store.runs).contains_key("a1"));
        assert!(crate::state::lock(&store.runs).contains_key("a2"));

        store.forget_account("a1").unwrap();

        let runs = crate::state::lock(&store.runs);
        assert!(!runs.contains_key("a1"));
        assert!(runs.contains_key("a2"));
    }
}

#[cfg(test)]
mod problem_tests {
    use super::*;

    #[test]
    fn a_problem_serializes_as_codes_and_the_cause_as_kind_and_detail() {
        let problem =
            Problem::new(ProblemKind::Move)
                .detail("Archive")
                .caused_by(&AppError::Unsupported(
                    crate::error::Capability::MoveOrUidplus,
                ));
        assert_eq!(
            serde_json::to_value(&problem).unwrap(),
            serde_json::json!({
                "kind": "move",
                "detail": "Archive",
                "cause": { "kind": "refused", "detail": "needs_move_or_uidplus" }
            })
        );
        assert_eq!(
            serde_json::to_value(Problem::new(ProblemKind::NoJunkFolder)).unwrap(),
            serde_json::json!({ "kind": "no_junk_folder" })
        );
        assert_eq!(
            problem.to_string(),
            "move Archive (Refused needs_move_or_uidplus)"
        );
    }
}

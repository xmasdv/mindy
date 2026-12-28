//! Generates and verifies `src/lib/ipc-types.generated.ts` from the Rust IPC
//! payload types using `ts-rs`.
//!
//! Run with `MINDY_UPDATE_IPC_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml ipc_types_are_up_to_date`
//! whenever an IPC struct or enum changes.

use std::path::PathBuf;

use ts_rs::{Config, TS};

use crate::autodiscover::{Discovered, Source as DiscoverSource};
use crate::cache::{CachedPage, StoredRow};
use crate::calendar::{
    CalendarInvitation, CalendarMethod, CalendarPerson, CalendarRsvpStatus, ImipReplyInput,
    ImipResponse,
};
use crate::commands::contacts::{AddressBook, PhotoInput, VcardExported, VcardVersion};
use crate::commands::signatures::SavedSignature;
use crate::contacts::import::{
    DuplicateAction, ImportFormat, ImportPreview, ImportSummary, PreviewRow, ProblemCode,
    RowDecision, RowProblem, RowStatus,
};
use crate::contacts::model::{
    Contact, ContactSource, Frequency, Group, LabeledValue, PostalAddress, RelatedPerson,
};
use crate::contacts::settings::ContactSettings;
use crate::conversations::{
    ConversationAction, ConversationActionResult, ConversationCursor, ConversationPage,
    ConversationRow, ThreadKey, ThreadSource,
};
use crate::cross_move::{MoveResult, MoveStatus};
use crate::drafts::{DraftDetail, DraftSaved};
use crate::error::{Cause, ErrorKind};
use crate::identities::Identity;
use crate::imap::{DeleteOutcome, DeleteResult};
use crate::message_ref::{FolderRef, MessageRef};
use crate::model::{
    Account, AccountUpdate, Address, AnsweredOutcome, AttachmentFile, AttachmentInfo,
    AttachmentRef, AuthMethod, Folder, FolderSnapshot, FolderStatus, ForwardAttachments,
    MessageDetail, MessageFlag, MessagePage, MessageSummary, NewPasswordAccount, OutgoingMessage,
    RemoteImages, Security, SendOutcome, ServerConfig, SpecialFolders, SpecialFoldersInfo,
    SpecialRole,
};
use crate::os_open::{LocalEmlDetail, MailtoDraft, OsOpenEvent};
use crate::rules::{
    Action, ApplyResult, Condition, Field, InvalidRule, MatchMode, Op, Problem, ProblemKind, Rule,
    RuleList,
};
use crate::search::{SearchFilters, SearchScope};
use crate::shell::{GeneralView, OpenTarget};
use crate::signature_images::{ImageFailure, ImageFailureKind, ImageReplacement, LocalImage};
use crate::signatures::{OptimizeSummary, Signature, SignatureImageFailure, Signatures};
use crate::subscriptions::{
    BlockSenderResult, SubscriptionGroup, SubscriptionsList, SweepAction, SweepPreview,
    SweepResult, UnsubscribeInfo,
};
use crate::trusted::SenderState;
use crate::undo_move::{UndoOutcome, UndoRefusal};
use crate::unified::{Criterion, UnifiedFailure, UnifiedMessage, UnifiedPage};
use crate::watch::{
    ChangedEvent, FolderStatusEvent, NewMailEvent, RateLimitEvent, StatusEvent, WatcherState,
};

const HEADER: &str = "\
// This file is generated from the Rust IPC types by `src-tauri/src/ts_bindings.rs`.
// Do not edit by hand. Regenerate with:
//   MINDY_UPDATE_IPC_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml ipc_types_are_up_to_date
";

fn export<T: TS>(cfg: &Config) -> String {
    format!("export {}", T::decl(cfg))
}

fn render() -> String {
    let cfg = Config::default();
    let decls = [
        // Errors
        export::<ErrorKind>(&cfg),
        export::<Cause>(&cfg),
        // Message and folder identity
        export::<FolderRef>(&cfg),
        export::<MessageRef>(&cfg),
        // Accounts, servers and folders
        export::<Security>(&cfg),
        export::<ServerConfig>(&cfg),
        export::<AuthMethod>(&cfg),
        export::<SpecialRole>(&cfg),
        export::<SpecialFolders>(&cfg),
        export::<SpecialFoldersInfo>(&cfg),
        export::<Account>(&cfg),
        export::<NewPasswordAccount>(&cfg),
        export::<AccountUpdate>(&cfg),
        export::<Identity>(&cfg),
        export::<DiscoverSource>(&cfg),
        export::<Discovered>(&cfg),
        export::<Folder>(&cfg),
        export::<FolderSnapshot>(&cfg),
        export::<FolderStatus>(&cfg),
        // Messages, cache, unified inbox and search
        export::<Address>(&cfg),
        export::<MessageFlag>(&cfg),
        export::<SenderState>(&cfg),
        export::<MessageSummary>(&cfg),
        export::<MessagePage>(&cfg),
        export::<StoredRow>(&cfg),
        export::<CachedPage>(&cfg),
        export::<Criterion>(&cfg),
        export::<UnifiedMessage>(&cfg),
        export::<UnifiedFailure>(&cfg),
        export::<UnifiedPage>(&cfg),
        export::<SearchScope>(&cfg),
        export::<SearchFilters>(&cfg),
        export::<AttachmentInfo>(&cfg),
        export::<RemoteImages>(&cfg),
        export::<CalendarMethod>(&cfg),
        export::<CalendarRsvpStatus>(&cfg),
        export::<CalendarPerson>(&cfg),
        export::<CalendarInvitation>(&cfg),
        export::<MessageDetail>(&cfg),
        // Outgoing mail, drafts, moves and deletes
        export::<AttachmentRef>(&cfg),
        export::<ForwardAttachments>(&cfg),
        export::<OutgoingMessage>(&cfg),
        export::<ImipResponse>(&cfg),
        export::<ImipReplyInput>(&cfg),
        export::<AnsweredOutcome>(&cfg),
        export::<SendOutcome>(&cfg),
        export::<MoveStatus>(&cfg),
        export::<MoveResult>(&cfg),
        export::<DeleteOutcome>(&cfg),
        export::<DeleteResult>(&cfg),
        export::<UndoRefusal>(&cfg),
        export::<UndoOutcome>(&cfg),
        export::<DraftSaved>(&cfg),
        export::<DraftDetail>(&cfg),
        export::<AttachmentFile>(&cfg),
        // Signatures
        export::<Signature>(&cfg),
        export::<ImageFailureKind>(&cfg),
        export::<ImageFailure>(&cfg),
        export::<ImageReplacement>(&cfg),
        export::<SavedSignature>(&cfg),
        export::<LocalImage>(&cfg),
        export::<SignatureImageFailure>(&cfg),
        export::<OptimizeSummary>(&cfg),
        export::<Signatures>(&cfg),
        // Rules
        export::<Field>(&cfg),
        export::<Op>(&cfg),
        export::<MatchMode>(&cfg),
        export::<Condition>(&cfg),
        export::<Action>(&cfg),
        export::<Rule>(&cfg),
        export::<ProblemKind>(&cfg),
        export::<Problem>(&cfg),
        export::<InvalidRule>(&cfg),
        export::<RuleList>(&cfg),
        export::<ApplyResult>(&cfg),
        // Shell and watcher events
        export::<GeneralView>(&cfg),
        export::<OpenTarget>(&cfg),
        export::<MailtoDraft>(&cfg),
        export::<OsOpenEvent>(&cfg),
        export::<LocalEmlDetail>(&cfg),
        export::<NewMailEvent>(&cfg),
        export::<ChangedEvent>(&cfg),
        export::<WatcherState>(&cfg),
        export::<StatusEvent>(&cfg),
        export::<FolderStatusEvent>(&cfg),
        export::<RateLimitEvent>(&cfg),
        // Address book (2.0 #229)
        export::<Contact>(&cfg),
        export::<LabeledValue>(&cfg),
        export::<PostalAddress>(&cfg),
        export::<RelatedPerson>(&cfg),
        export::<ContactSource>(&cfg),
        export::<Group>(&cfg),
        export::<Frequency>(&cfg),
        export::<AddressBook>(&cfg),
        export::<ContactSettings>(&cfg),
        export::<PhotoInput>(&cfg),
        export::<VcardVersion>(&cfg),
        export::<VcardExported>(&cfg),
        // Import (2.0 #230)
        export::<ImportFormat>(&cfg),
        export::<ProblemCode>(&cfg),
        export::<DuplicateAction>(&cfg),
        export::<RowStatus>(&cfg),
        export::<PreviewRow>(&cfg),
        export::<ImportPreview>(&cfg),
        export::<RowProblem>(&cfg),
        export::<RowDecision>(&cfg),
        export::<ImportSummary>(&cfg),
        // Conversations (2.0 #211)
        export::<ThreadKey>(&cfg),
        export::<ThreadSource>(&cfg),
        export::<ConversationRow>(&cfg),
        export::<ConversationCursor>(&cfg),
        export::<ConversationPage>(&cfg),
        export::<ConversationAction>(&cfg),
        export::<ConversationActionResult>(&cfg),
        // Subscriptions (2.0 #213)
        export::<UnsubscribeInfo>(&cfg),
        export::<SubscriptionGroup>(&cfg),
        export::<SubscriptionsList>(&cfg),
        export::<BlockSenderResult>(&cfg),
        export::<SweepPreview>(&cfg),
        export::<SweepAction>(&cfg),
        export::<SweepResult>(&cfg),
    ];
    format!("{HEADER}\n{}\n", decls.join("\n"))
}

fn target_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("lib")
        .join("ipc-types.generated.ts")
}

#[test]
fn ipc_types_are_up_to_date() {
    let expected = render();
    let path = target_path();
    if std::env::var_os("MINDY_UPDATE_IPC_TYPES").is_some() {
        std::fs::write(&path, &expected).expect("write generated IPC types");
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
        .replace("\r\n", "\n");
    assert_eq!(
        actual, expected,
        "src/lib/ipc-types.generated.ts is out of date with the Rust IPC types. \
         Regenerate it with: MINDY_UPDATE_IPC_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml ipc_types_are_up_to_date"
    );
}

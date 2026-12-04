//! gy's new core, split into four layers with dependencies pointing upward
//! only (D-76): `store` (transactions, ID generation, history, format
//! version), then `model` (the five node types and their invariants), then
//! `ops` (operations), then `views` (derived projections).
//!
//! Only `model::free_attribute` reads a node attribute by a string key; every
//! other field is typed.
//!
//! Internal to gy: the API carries no compatibility promise (d-4d37).
mod model;
mod ops;
mod store;
mod versions;
mod views;

pub use model::{
    Alias, Approval, Attributes, Cancellation, Closed, ClosedBy, Closure, Completion, Criterion,
    CriterionState, Decision, DecisionScope, Edge, FreeAttributes, Link, Need, NeedState, Node,
    NodeData, NodeId, NodeKind, Question, Ref, Relation, Requirement, RequirementState, Revision,
    bearer_count, criterion_satisfied, criterion_state, criterion_wait, decision_bound,
    free_attribute, need_state, question_open, requirement_in_progress, unwaited,
    unwaited_questions,
};
/// This build's rule as a gate, for a caller that owns the order such as
/// `gy remote set` (n-f921). Not part of the public reading surface.
#[doc(hidden)]
pub use ops::Rules;
pub use ops::{
    CriterionAdd, CriterionSatisfy, Decide, Edit, NeedAdd, NeedClose, Operation, Outcome,
    QuestionAdd, QuestionClose, Repository, ReqAdd, ReqApprove, ReqCancel, ReqDone, ReqRevise,
    Retire, ScopeRename, Undo, advice_for, config, link, local_clock, local_day_start, local_time,
    retry, sync,
};
pub use store::remote::{
    Join, Pulled, Range, Rounds, Share, Sync, clear_rejected, join_check, join_notice, join_run,
    reconcile, record_error, record_timeout, record_timeout_after, rejected_notices, share_check,
    share_upload, sync_error,
};
pub use store::{
    Actor, Error, ErrorKind, FileStore, FormatVersion, HistoryEntry, IdSource, MemoryStore, Result,
    Store, SyncStatus, UndoneKind, file, format, location, log,
};
/// The write-time gate and its open default, for a test that installs its own
/// (n-557f). Not part of the public reading surface.
#[doc(hidden)]
pub use store::{
    Gate, Open,
    remote::{sync_with, sync_with_completion},
};
pub use versions::{max_version, newer_than, triple};
pub use views::{
    DatedWaiting, DueRow, EGO_LIMIT, EdgeLine, Ego, EgoEdge, EgoNode, Filter, Handover, Listing,
    LogRow, Match, Narrowed, NextRow, NodeRow, Now, ProgressRow, Publication, Ready,
    RequirementLine, Resume, Retraction, Row, Shown, SyncRow, Waiting, Warning, WithdrawalLine,
    ego, handover, handover_on, list, matches, next, next_on, now, publish, show, status_of,
    sync_row,
};

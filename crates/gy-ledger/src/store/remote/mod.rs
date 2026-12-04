//! The git-backed copy of a ledger (n-6f47, d-39f6). The store layer is the
//! only place that knows the remote exists; model, ops, and views do not.
pub mod git;
mod guard;
mod join;
mod narrows;
mod origin;
mod prepare;
mod push;
pub mod rebase;
mod recovery;
mod rejected;
pub mod report;
mod rounds;
mod rules;
pub mod shape;
mod share;
mod state;
pub mod sync;

pub use join::{Join, check as join_check, notice as join_notice, run as join_run};
pub use origin::shared_copy;
pub use prepare::reconcile;
pub use rejected::{clear_rejected, rejected_notices};
pub use report::{Pulled, Range, Sync};
pub use rounds::Rounds;
pub use share::{Share, check as share_check, upload as share_upload};
pub use state::{record_error, record_timeout, record_timeout_after, sync_error};
pub use sync::{sync_with, sync_with_completion};

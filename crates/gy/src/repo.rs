//! Finding the repository root and opening its ledger for reading. Reads never
//! create a ledger; the first write does (N-63).
use gy_ledger::{
    Actor, Error, FileStore, FormatVersion, Repository, Result, config, format, location,
};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A placeholder actor for reads. Only a write names the real `GY_ACTOR`.
const READ_ACTOR: &str = "gy-read";

/// `start`, or the current directory, as a real path.
fn here(start: Option<&Path>) -> Result<PathBuf> {
    match start {
        Some(dir) => dir
            .canonicalize()
            .map_err(|_| Error::invalid(format!("no directory {}", dir.display()))),
        None => Ok(std::env::current_dir()?),
    }
}

/// The directory `gy init` writes into: `-C` if given, else the current
/// directory, canonicalized so the report names a real path (n-29b3).
pub fn init_dir(start: Option<&Path>) -> Result<PathBuf> {
    here(start)
}

/// The nearest ancestor of `start` (or the current directory) that holds
/// `gy.toml`, or `None` when there is none (n-29b3). A `.git` entry (a
/// directory, or a file for a worktree or submodule) bounds the search: below
/// one repository's gy.toml is never used (d-0a47).
pub fn find_root(start: Option<&Path>) -> Result<Option<PathBuf>> {
    let mut dir = here(start)?;
    loop {
        if dir.join("gy.toml").is_file() {
            return Ok(Some(dir));
        }
        if std::fs::symlink_metadata(dir.join(".git")).is_ok() {
            return Ok(None);
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return Ok(None),
        }
    }
}

/// The directory that holds `gy.toml`, starting at `start` (or the current
/// directory) and walking up.
pub fn root(start: Option<&Path>) -> Result<PathBuf> {
    find_root(start)?.ok_or_else(|| {
        Error::invalid(
            "no gy.toml found; pass -C <dir> to name the repository,\n\
             or run gy init <scope> to start one",
        )
    })
}

/// Resolve the ledger separately from gy.toml. A mapped worktree must not
/// disable sharing on the ledger the other checkouts are still using.
pub fn ledger(root: &Path) -> Result<(PathBuf, bool)> {
    let (ledger, previous) = location::ledger_dirs(root);
    let Some(previous) = previous else {
        return Ok((ledger, false));
    };
    if let Some(warning) = location::legacy_warning(&previous, &ledger) {
        eprintln!("{warning}");
    }
    if ledger.join("remote").is_file() && config::read(root)?.remote.is_none() {
        return Err(Error::invalid(
            "this worktree's gy.toml needs a remote to use the shared ledger. Update gy.toml to match the main worktree.",
        ));
    }
    Ok((ledger, true))
}

/// Open the ledger at `ledger` for reading. A missing ledger is an error and
/// is never created here.
pub fn open(ledger: &Path) -> Result<Repository<FileStore>> {
    if !ledger.join(format::FILE).is_file() {
        return Err(Error::invalid(format!("no ledger at {}", ledger.display())));
    }
    let store = FileStore::open_with(ledger, |_| Some(READ_ACTOR.to_string()))?;
    announce_migration(&store);
    Ok(Repository::new(store))
}

/// Open the ledger for writing, creating it on first use. The actor comes from
/// `GY_ACTOR`; an unset actor is an error.
pub fn open_write(ledger: &Path) -> Result<Repository<FileStore>> {
    Actor::from_env()?;
    if !ledger.join(format::FILE).is_file() {
        std::fs::create_dir_all(ledger)?;
        format::write(ledger, FormatVersion::CURRENT)?;
    }
    let store = FileStore::open(ledger)?;
    announce_migration(&store);
    Ok(Repository::new(store))
}

/// Tell the reader, on stderr, when this open ran a format migration (n-f8a2).
/// Standard output, including `--json`, is never touched.
fn announce_migration(store: &FileStore) {
    let Some((from, to)) = store.migrated() else {
        return;
    };
    let version = env!("CARGO_PKG_VERSION");
    eprintln!(
        "gy {version} migrated this ledger from format {from} to {to}; what changed for you: CHANGELOG {version} Updating (https://github.com/aq2bq/gy/blob/main/CHANGELOG.md)"
    );
}

/// Start a detached `gy remote sync` after a write, unless one is already
/// running (n-ecbf). Joining an empty remote leaves no marker (r-b647).
/// Output goes to the copy's `sync.log` so the write does not wait for sync.
pub fn background_sync(root: &Path, ledger: &Path) -> Result<()> {
    if !ledger.join("remote").is_file() && config::read(root)?.remote.is_none() {
        return Ok(());
    }
    let pid_path = ledger.join("sync.pid");
    if read_pid(&pid_path).is_some_and(process_alive) {
        return Ok(());
    }
    let log = sync_log(ledger)?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("-C")
        .arg(root)
        .arg("remote")
        .arg("sync")
        .env(BACKGROUND_SYNC, "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let child = command.spawn()?;
    std::fs::write(&pid_path, child.id().to_string())?;
    Ok(())
}

const BACKGROUND_SYNC: &str = "GY_SYNC_BACKGROUND";
pub const HANDOVER_SYNC_SECS: u64 = 5;
pub const SERVE_SYNC_SECS: u64 = 10;

pub fn sync_timeout() -> Option<u64> {
    match std::env::var(BACKGROUND_SYNC).ok().as_deref() {
        Some("1") => Some(30),
        Some("handover") => Some(HANDOVER_SYNC_SECS),
        Some("serve") => Some(SERVE_SYNC_SECS),
        _ => None,
    }
}

/// End the git a sync still runs when it gives up at its deadline. Left alone,
/// that git keeps running under init after the sync exits, and the next sync
/// starts beside it. A sync gy starts leads its own process group
/// (`process_group(0)` in this file), so the group is this process and the git
/// below it. The signal ends this process too: record the give-up first. A
/// sync that shares its caller's group signals nothing.
#[cfg(unix)]
pub fn stop_group() {
    let me = std::process::id().to_string();
    if !leads_group(&me) {
        return;
    }
    let _ = Command::new("kill")
        .args(["-s", "TERM", "--"])
        .arg(format!("-{me}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(not(unix))]
pub fn stop_group() {}

#[cfg(unix)]
fn leads_group(pid: &str) -> bool {
    Command::new("ps")
        .args(["-o", "pgid=", "-p", pid])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|output| String::from_utf8_lossy(&output.stdout).trim() == pid)
}

fn sync_log(ledger: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger.join("sync.log"))
}

/// Handover and serve consume the child output themselves.
pub fn log_compaction_warning(ledger: &Path, warning: &str) -> std::io::Result<()> {
    writeln!(sync_log(ledger)?, "warning: {warning}")
}

/// Say once, on stderr, which refused writes this copy still carries (n-ecbf
/// 2B2). Standard output is never touched.
pub fn announce_rejected(ledger: &Path) {
    for notice in gy_ledger::rejected_notices(ledger) {
        eprintln!("{notice}");
    }
}

/// Wait for the sync outcome before handover. The child limits the transfer
/// to five seconds and signals the outcome before packing local objects.
pub fn refresh(root: &Path, ledger: &Path) -> Result<()> {
    if !ledger.join("remote").is_file() {
        return Ok(());
    }
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("-C")
        .arg(root)
        .arg("remote")
        .arg("sync")
        .env(BACKGROUND_SYNC, "handover")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let mut signal = [0];
    let mut stdout = child.stdout.take().expect("handover sync stdout is piped");
    if stdout.read(&mut signal)? == 0 {
        child.wait()?;
    } else {
        // The handover command exits after reading the ledger. The sync
        // child can continue packing while handover reads and exits.
        child.try_wait()?;
    }
    Ok(())
}

/// What one `gy serve` sync tick did (n-94bb).
pub enum Tick {
    /// A sync ran and moved the copy; the first line to log.
    Out(String),
    /// A sync ran but failed; the last error's first line.
    Failed(String),
    /// A sync ran with nothing to say (up to date or both ends empty).
    Silent,
    /// Another sync holds the copy; this tick does nothing.
    Skipped,
}

const SERVE_SYNC: &str = "GY_SYNC_SERVE";
const EMPTY_SYNC_EXIT: i32 = 3;

/// The serve child distinguishes an empty sync from a failure without parsing
/// its display output. The CLI still reports the usual error and exits with 2.
pub fn error_exit_code(error: &Error) -> i32 {
    if error.is_nothing_to_sync() && std::env::var(SERVE_SYNC).ok().as_deref() == Some("1") {
        EMPTY_SYNC_EXIT
    } else {
        2
    }
}

/// One sync for `gy serve`. The child limits the transfer to ten seconds
/// (n-94bb) and can then pack local objects. Its first line is the tick report.
pub fn sync_tick(root: &Path, ledger: &Path) -> Tick {
    if read_pid(&ledger.join("sync.pid")).is_some_and(process_alive) {
        return Tick::Skipped;
    }
    let Some(child) = spawn_sync(root) else {
        return Tick::Failed("could not start gy remote sync".to_string());
    };
    let _ = std::fs::write(ledger.join("sync.pid"), child.id().to_string());
    let Ok(output) = child.wait_with_output() else {
        return Tick::Failed(last_error(ledger));
    };
    if output.status.code() == Some(EMPTY_SYNC_EXIT) {
        return Tick::Silent;
    }
    if !output.status.success() {
        return Tick::Failed(last_error(ledger));
    }
    let first = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    if first.starts_with("up to date") {
        Tick::Silent
    } else {
        Tick::Out(first)
    }
}

/// The child `gy remote sync` serve waits for, with its output on a pipe.
fn spawn_sync(root: &Path) -> Option<std::process::Child> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command
        .arg("-C")
        .arg(root)
        .arg("remote")
        .arg("sync")
        .env(SERVE_SYNC, "1")
        .env(BACKGROUND_SYNC, "serve")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn().ok()
}

/// The first line of the copy's `sync.state` last error, when there is one.
fn last_error(ledger: &Path) -> String {
    std::fs::read_to_string(ledger.join("sync.state"))
        .ok()
        .and_then(|text| serde_json::from_str::<gy_ledger::SyncStatus>(&text).ok())
        .and_then(|state| state.last_error)
        .map(|error| error.lines().next().unwrap_or_default().to_string())
        .unwrap_or_else(|| "sync failed".to_string())
}

fn read_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Best effort: `kill -0` says the pid is still alive (n-ecbf).
fn process_alive(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

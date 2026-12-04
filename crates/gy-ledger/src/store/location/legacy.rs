//! Check whether the old worktree copy holds writes that still need attention.
use super::super::{Error, Result, log, remote::git};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::time::SystemTime;

/// The old copy stays in place. A warning names it so its writes can be
/// recovered even when the main copy is missing or cannot be checked.
pub fn legacy_warning(old: &Path, current: &Path) -> Option<String> {
    if old == current {
        return None;
    }
    let reason = match covered(old, current) {
        Ok(true) => return None,
        Ok(false) => "has writes absent from the main ledger or its last known remote",
        Err(_) => "could not be checked for writes missing from the main ledger or its remote",
    };
    Some(format!(
        "warning: old worktree ledger at {} {reason}. The files remain there. This worktree now uses {}",
        old.display(),
        current.display()
    ))
}

fn covered(old: &Path, current: &Path) -> Result<bool> {
    let Some(check) = Check::read(old, current)? else {
        return Ok(true);
    };
    // A sibling keeps the cache outside the old copy's Git work tree, where
    // older gy versions could stage it during sync.
    let key = current.file_name().unwrap_or_default().to_string_lossy();
    let cache = old.with_extension(format!("checked-{key}"));
    if fs::read(&cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Check>(&bytes).ok())
        .is_some_and(|verified| check.still_covered_by(&verified))
    {
        return Ok(true);
    }
    let old_log = fs::read(old.join(log::FILE))?;
    let complete = old_log
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |last| last + 1);
    if complete != 0 && !comparison_log(old, current, &check)?.starts_with(&old_log[..complete]) {
        return Ok(false);
    }
    if Check::read(old, current)?.is_some_and(|now| now.still_covered_by(&check)) {
        cache_check(&cache, &check);
        return Ok(true);
    }
    Err(Error::invalid("a ledger log changed during the check"))
}

fn comparison_log(old: &Path, current: &Path, check: &Check) -> Result<Vec<u8>> {
    if check.remote {
        if !git::is_repo(old) {
            return Err(Error::invalid("the old copy is not a Git repository"));
        }
        let branch = git::head_branch(old)?;
        // HEAD can contain commits whose push failed. Check the last known
        // state of origin without fetching or changing the old copy.
        return git::show(old, &format!("refs/remotes/origin/{branch}"), log::FILE)
            .map(String::into_bytes)
            .ok_or_else(|| Error::invalid("the old copy has no known upstream log"));
    }
    match &check.current {
        Some(_) => Ok(fs::read(current.join(log::FILE))?),
        None => Ok(Vec::new()),
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
struct Check {
    old: Stamp,
    current: Option<Stamp>,
    remote: bool,
    append_only: bool,
}

impl Check {
    fn read(old: &Path, current: &Path) -> Result<Option<Self>> {
        let Some(stamp) = Stamp::read(&old.join(log::FILE))? else {
            return Ok(None);
        };
        // A once-shared copy can still have a Git origin after its marker
        // was removed. A plain local ledger never needs the Git executable.
        let remote = was_shared(old);
        let append_only = !remote && !was_shared(current);
        let current = if remote {
            None
        } else {
            Stamp::read(&current.join(log::FILE))?
        };
        Ok(Some(Self {
            old: stamp,
            current,
            remote,
            append_only,
        }))
    }

    fn still_covered_by(&self, verified: &Self) -> bool {
        if self.old != verified.old
            || self.remote != verified.remote
            || self.append_only != verified.append_only
        {
            return false;
        }
        self.current == verified.current
            || self.append_only
                && self
                    .current
                    .as_ref()
                    .zip(verified.current.as_ref())
                    .is_some_and(|(now, then)| now.is_append_of(then))
    }
}

fn was_shared(dir: &Path) -> bool {
    dir.join(".git").exists() || dir.join("remote").exists()
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl Stamp {
    fn read(path: &Path) -> Result<Option<Self>> {
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        Ok(Some(Self {
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino())
            },
        }))
    }

    // A growing log at the same inode in a local ledger keeps its prefix.
    // Sync can rewrite a shared log, so those checks compare the whole stamp.
    #[cfg(unix)]
    fn is_append_of(&self, previous: &Self) -> bool {
        self.len > previous.len && self.identity == previous.identity
    }

    #[cfg(not(unix))]
    fn is_append_of(&self, _previous: &Self) -> bool {
        false
    }
}

fn cache_check(path: &Path, check: &Check) {
    let Ok(bytes) = serde_json::to_vec(check) else {
        return;
    };
    let temporary = path.with_extension(format!("check-{}.tmp", std::process::id()));
    let Ok(mut file) = fs::File::create_new(&temporary) else {
        return;
    };
    let written = file.write_all(&bytes);
    drop(file);
    if written.and_then(|()| fs::rename(&temporary, path)).is_err() {
        let _ = fs::remove_file(temporary);
    }
}

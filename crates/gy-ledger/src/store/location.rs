//! Where the canonical ledger lives: outside the repository, under the XDG
//! data directory, keyed by the repository root (AC-44, D-82). The repository
//! keeps only `gy.toml`.
use std::fs;
use std::path::{Path, PathBuf};

mod legacy;
pub use legacy::legacy_warning;

/// The base data directory: `XDG_DATA_HOME`, or `$HOME/.local/share`.
pub fn base_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".local/share")
}

/// The stable key for the directory holding gy.toml, mapped to the main
/// worktree when Git's metadata identifies one.
pub fn key(root: &Path) -> String {
    keys(root).0
}

fn path_key(path: &Path) -> String {
    format!("{:08x}", super::fnv1a(&path.to_string_lossy()))
}

fn keys(root: &Path) -> (String, Option<String>) {
    let path = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let original = path_key(&path);
    match linked_root(&path) {
        Some(main) => (path_key(&main), Some(original)),
        None => (original, None),
    }
}

/// The ledger directory for a root under an explicit base (tests pass one).
pub fn dir_in(base: &Path, root: &Path) -> PathBuf {
    base.join("gy").join(key(root))
}

/// The ledger directory for a root under the default base.
pub fn ledger_dir(root: &Path) -> PathBuf {
    dir_in(&base_dir(), root)
}

/// The current ledger directory and, for a mapped worktree, the directory its
/// old key selected. Both honor the same XDG data directory.
pub fn ledger_dirs(root: &Path) -> (PathBuf, Option<PathBuf>) {
    let base = base_dir().join("gy");
    let (current, previous) = keys(root);
    (base.join(current), previous.map(|key| base.join(key)))
}

/// Check only the nearest Git boundary. A submodule's .git file points to an
/// administrative directory without a commondir. A linked submodule or a
/// separate Git directory can have a commondir without identifying the main
/// checkout. Both continue to use their original keys.
fn linked_root(root: &Path) -> Option<PathBuf> {
    let worktree = root
        .ancestors()
        .find(|dir| fs::symlink_metadata(dir.join(".git")).is_ok())?;
    let git_file = worktree.join(".git");
    if !git_file.is_file() {
        return None;
    }
    let git_dir = git_path(&git_file, worktree, b"gitdir: ")?;
    let common = git_path(&git_dir.join("commondir"), &git_dir, b"")?;
    if git_dir.parent()? != common.join("worktrees") {
        return None;
    }
    let main = main_tree(&common)?;
    let path = main.join(root.strip_prefix(worktree).ok()?);
    Some(path.canonicalize().unwrap_or(path))
}

fn git_path(file: &Path, base: &Path, prefix: &[u8]) -> Option<PathBuf> {
    let bytes = fs::read(file).ok()?;
    let value = bytes.strip_prefix(prefix)?;
    let value = value.strip_suffix(b"\n").unwrap_or(value);
    let value = value.strip_suffix(b"\r").unwrap_or(value);
    if value.is_empty() {
        return None;
    }
    #[cfg(unix)]
    let value = {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(value)
    };
    #[cfg(not(unix))]
    let value = std::str::from_utf8(value).ok()?;
    base.join(value).canonicalize().ok()
}

fn main_tree(common: &Path) -> Option<&Path> {
    let config = fs::read_to_string(common.join("config")).ok()?;
    // Git writes this setting for a bare repository, which has no checkout.
    let bare = config
        .lines()
        .map(str::trim)
        .skip_while(|line| !line.eq_ignore_ascii_case("[core]"))
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .any(|line| {
            line.split_once('=').is_some_and(|(key, value)| {
                key.trim().eq_ignore_ascii_case("bare") && value.trim().eq_ignore_ascii_case("true")
            })
        });
    if bare {
        return Some(common);
    }
    common.parent().filter(|_| common.ends_with(".git"))
}

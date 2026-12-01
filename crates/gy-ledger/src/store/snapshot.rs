//! The snapshot: a derived file with the current nodes and sequence. It is
//! rewritten on every commit and may be deleted; the log alone restores the
//! same result (D-82).
use super::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// The snapshot file name.
pub const FILE: &str = "snapshot.json";

#[derive(Debug, Serialize, Deserialize)]
struct Snapshot {
    seq: u64,
    nodes: BTreeMap<String, Value>,
}

/// Read the snapshot. A missing or unreadable file is `None`, so the caller
/// falls back to replaying the whole log.
pub fn read(dir: &Path) -> Option<(u64, BTreeMap<String, Value>)> {
    let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
    let snapshot: Snapshot = serde_json::from_str(&text).ok()?;
    Some((snapshot.seq, snapshot.nodes))
}

/// Write to a private temporary file before atomically replacing the snapshot.
/// Concurrent reads in one `gy serve` process can rebuild a missing snapshot.
/// A unique name per write keeps one rename from consuming another write's
/// temporary file (r-e6ab).
pub fn write(dir: &Path, seq: u64, nodes: &BTreeMap<String, Value>) -> Result<()> {
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let snapshot = Snapshot {
        seq,
        nodes: nodes.clone(),
    };
    let text = serde_json::to_string(&snapshot).map_err(|e| Error::invalid(e.to_string()))?;
    let pid = std::process::id();
    let (temporary, mut file) = loop {
        let serial = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".snapshot.{pid}.{serial}.tmp"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (path, file),
            // An earlier process with the same PID may have left this file behind.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    };
    let written = file.write_all(text.as_bytes());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, dir.join(FILE)));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FILE, read, write};
    use serde_json::Value;
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::Barrier;

    #[test]
    fn concurrent_writes_in_one_process_leave_a_complete_snapshot() {
        const WRITERS: usize = 8;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let start = Barrier::new(WRITERS);
        let nodes = BTreeMap::from([("one".into(), Value::String("x".repeat(64 * 1024)))]);
        std::thread::scope(|threads| {
            for seq in 1..=WRITERS as u64 {
                let (start, nodes) = (&start, &nodes);
                threads.spawn(move || {
                    start.wait();
                    write(dir, seq, nodes).unwrap();
                });
            }
        });
        let (seq, stored) = read(dir).unwrap();
        assert!((1..=WRITERS as u64).contains(&seq));
        assert_eq!(stored, nodes);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[test]
    fn failed_rename_returns_an_error_and_removes_the_temporary_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::create_dir(dir.join(FILE)).unwrap();

        assert!(write(dir, 0, &BTreeMap::new()).is_err());
        assert!(dir.join(FILE).is_dir());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}

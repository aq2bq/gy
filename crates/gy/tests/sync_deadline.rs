#![cfg(unix)]
//! A sync that gives up at its deadline ends the git it was running. Left
//! alone, that git keeps running under init, and the next sync starts beside
//! it.

mod common;
use common::{Fixture, fixture, ident, stderr};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
}

fn shared_copy() -> Fixture {
    ident();
    let fx = fixture();
    let remote = fx.root.join("remote.git");
    git(&fx.root, &["init", "--bare", remote.to_str().unwrap()]);
    std::fs::write(
        fx.root.join("gy.toml"),
        format!("remote = \"file://{}\"\n\n[scopes.a]\n", remote.display()),
    )
    .unwrap();
    fx.seed(&[common::criterion("0001", "seed")]);
    let output = fx.run(&["remote", "sync"]);
    assert!(output.status.success(), "{}", stderr(&output));
    fx
}

/// A remote that never answers: `git fetch` leaves its pid and then only
/// waits. Every other command goes to the real Git.
fn stalled_fetch(fx: &Fixture, args: &[&str]) -> (Command, PathBuf) {
    let bin = fx.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let script = bin.join("git");
    std::fs::write(
        &script,
        r#"#!/bin/sh
for arg in "$@"; do
  if [ "$arg" = fetch ]; then
    echo $$ > "$GY_TEST_FETCH_PID"
    exec sleep 60
  fi
done
exec "$GY_TEST_GIT" "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|exe| exe.is_file())
        .unwrap();
    let pid = fx.root.join("fetch.pid");
    let mut command = fx.command(args);
    command
        .env(
            "PATH",
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path))).unwrap(),
        )
        .env("GY_TEST_GIT", real)
        .env("GY_TEST_FETCH_PID", &pid);
    (command, pid)
}

fn fetch_pid(path: &Path) -> String {
    std::fs::read_to_string(path)
        .expect("the sync reached git fetch")
        .trim()
        .to_string()
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn end(pid: &str) {
    let _ = Command::new("kill")
        .arg(pid)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn gone_within(pid: &str, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

fn last_error(fx: &Fixture) -> String {
    let state = std::fs::read(fx.ledger().join("sync.state")).unwrap();
    let state: gy_ledger::SyncStatus = serde_json::from_slice(&state).unwrap();
    state.last_error.unwrap_or_default()
}

#[test]
fn a_sync_that_gives_up_ends_the_git_it_was_running() {
    let fx = shared_copy();
    let (mut handover, pid) = stalled_fetch(&fx, &["handover"]);
    let output = handover.output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));

    let pid = fetch_pid(&pid);
    let gone = gone_within(&pid, Duration::from_secs(5));
    end(&pid);
    assert!(gone, "git fetch outlived the sync that gave up");
    assert!(
        last_error(&fx).contains("gave up after 5 seconds while fetching"),
        "{}",
        last_error(&fx)
    );
}

/// Started by hand with the deadline variable, the sync shares its caller's
/// process group. It must not signal a group it does not lead: that would end
/// the caller. This test is in that group.
#[test]
fn a_sync_in_its_callers_group_signals_nothing() {
    let fx = shared_copy();
    let (mut sync, pid) = stalled_fetch(&fx, &["remote", "sync"]);
    let output = sync.env("GY_SYNC_BACKGROUND", "handover").output().unwrap();

    let pid = fetch_pid(&pid);
    let left = alive(&pid);
    end(&pid);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(left, "the sync signalled a group it does not lead");
    assert!(
        last_error(&fx).contains("gave up after 5 seconds while fetching"),
        "{}",
        last_error(&fx)
    );
}

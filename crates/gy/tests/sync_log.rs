//! `gy serve`'s sync log (n-08ae, ac-11c9): a failure line and its way out.
//! Local remotes only; a copy is made first, then its origin is broken.
mod common;
use common::{fixture, stderr, stdout};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn init_remote(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let out = Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(dir)
        .output()
        .unwrap();
    assert!(out.status.success());
}

fn write_toml(fx: &common::Fixture, remote: &str) {
    std::fs::write(
        fx.root.join("gy.toml"),
        format!("remote = \"{remote}\"\n\n[scopes.a]\n"),
    )
    .unwrap();
}

/// Collect the child's standard error until it holds a `sync failed: ` line and
/// the `  → ` line after it, or until `deadline` has passed (n-a237).
fn failure_lines(child: &mut std::process::Child, deadline: Duration) -> String {
    use std::io::{BufRead, BufReader};
    let stderr = child.stderr.take().expect("the child's stderr is piped");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let started = std::time::Instant::now();
    let mut seen = String::new();
    while started.elapsed() < deadline {
        if let Ok(line) = receiver.recv_timeout(Duration::from_millis(200)) {
            seen.push_str(&line);
            seen.push('\n');
        }
        if seen.contains("sync failed: ") && seen.contains("  → ") {
            break;
        }
    }
    seen
}

/// The first sync: it makes the copy and pushes the seed, as `gy remote sync` does.
fn front_sync(fx: &common::Fixture) {
    let out = Command::new(env!("CARGO_BIN_EXE_gy"))
        .current_dir(&fx.root)
        .env("XDG_DATA_HOME", &fx.data)
        .env("GY_ACTOR", "piko")
        .env("GIT_AUTHOR_NAME", "piko")
        .env("GIT_AUTHOR_EMAIL", "piko@example.com")
        .env("GIT_COMMITTER_NAME", "piko")
        .env("GIT_COMMITTER_EMAIL", "piko@example.com")
        .arg("remote")
        .arg("sync")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

fn wait_for(mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn wait_for_empty_round(pid_path: &Path, previous: &mut Option<u32>) -> bool {
    wait_for(|| {
        let Some(pid) = std::fs::read_to_string(pid_path)
            .ok()
            .and_then(|text| text.trim().parse::<u32>().ok())
        else {
            return false;
        };
        if *previous == Some(pid)
            || Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        {
            return false;
        }
        *previous = Some(pid);
        true
    })
}

#[test]
fn serve_waits_quietly_for_the_first_remote_write() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    init_remote(&remote);
    let url = format!("file://{}", remote.display());
    let fx = fixture();
    write_toml(&fx, &url);

    let manual = fx.run(&["remote", "sync"]);
    assert_eq!(manual.status.code(), Some(2));
    assert!(stdout(&manual).is_empty());
    assert_eq!(
        stderr(&manual),
        "nothing to sync: the remote and this copy are both empty\n"
    );
    let json = fx.run(&["--json", "remote", "sync"]);
    assert_eq!(json.status.code(), Some(2));
    assert!(stderr(&json).is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&json.stdout).unwrap(),
        serde_json::json!({"code": 2, "message": stderr(&manual).trim_end()})
    );

    let ledger = fx.ledger();
    let mut child = fx
        .command(&["serve"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid_path = ledger.join("sync.pid");
    let mut previous = None;
    let two_rounds = wait_for_empty_round(&pid_path, &mut previous)
        && wait_for_empty_round(&pid_path, &mut previous);

    let pulled = two_rounds && {
        let peer = fixture();
        write_toml(&peer, &url);
        peer.seed(&[common::criterion("0001", "first write from the peer")]);
        front_sync(&peer);
        wait_for(|| {
            std::fs::read_to_string(ledger.join("sync.state"))
                .ok()
                .and_then(|text| serde_json::from_str::<gy_ledger::SyncStatus>(&text).ok())
                .is_some_and(|state| state.last_ok_seq == Some(1))
        })
    };
    let _ = child.kill();
    let log = stderr(&child.wait_with_output().unwrap());

    assert!(two_rounds, "serve did not finish two empty rounds: {log}");
    assert!(pulled, "serve did not take in the peer's write: {log}");
    let events = std::fs::read_to_string(ledger.join("events.jsonl")).unwrap();
    assert!(events.contains("first write from the peer"), "{events}");
    assert!(
        !log.contains("sync failed")
            && !log.contains("still failing since")
            && !log.contains("recovered after"),
        "serve logged a sync failure: {log}"
    );
}

#[test]
fn serve_logs_the_failure_and_its_way_out() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    init_remote(&remote);
    let fx = fixture();
    write_toml(&fx, &format!("file://{}", remote.display()));
    fx.seed(&[common::criterion("0001", "an ac")]);
    front_sync(&fx);

    // Point the whole copy at a dead remote so the next round fails fast and
    // offline with its way out. Only the origin is not enough: a copy whose
    // origin disagrees with its marker is refused without URL advice (n-9f9d).
    let dead = "file:///nonexistent/ledger.git";
    std::fs::write(
        fx.root.join("gy.toml"),
        format!("remote = \"{dead}\"\n\n[scopes.a]\n"),
    )
    .unwrap();
    std::fs::write(fx.ledger().join("remote"), dead).unwrap();
    let out = Command::new("git")
        .current_dir(fx.ledger())
        .args(["remote", "set-url", "origin", dead])
        .output()
        .unwrap();
    assert!(out.status.success());

    let mut child = Command::new(env!("CARGO_BIN_EXE_gy"))
        .current_dir(&fx.root)
        .env("XDG_DATA_HOME", &fx.data)
        .env("GY_ACTOR", "piko")
        .arg("serve")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Wait for the event, not for a span of time (n-a237): read the child's
    // standard error until the failure and its way out have both appeared, or
    // a generous deadline passes on a loaded machine.
    let err = failure_lines(&mut child, Duration::from_secs(30));
    let _ = child.kill();
    let _ = child.wait();

    assert!(err.contains("sync failed: "), "{err}");
    assert!(
        err.contains("  → "),
        "the way out is on the next line: {err}"
    );
}

/// A sync that fails before its body still leaves its reason in `sync.state`,
/// so serve logs the reason instead of the bare `sync failed` (n-9f9d).
#[test]
fn remote_sync_without_remote_records_reason_in_state() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    init_remote(&remote);
    let fx = fixture();
    write_toml(&fx, &format!("file://{}", remote.display()));
    fx.seed(&[common::criterion("0001", "an ac")]);
    front_sync(&fx);

    std::fs::write(fx.root.join("gy.toml"), "[scopes.a]\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_gy"))
        .current_dir(&fx.root)
        .env("XDG_DATA_HOME", &fx.data)
        .env("GY_ACTOR", "piko")
        .arg("remote")
        .arg("sync")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("gy.toml has no remote"),
        "{}",
        stderr(&out)
    );
    let state = std::fs::read_to_string(fx.ledger().join("sync.state")).unwrap();
    assert!(state.contains("gy.toml has no remote"), "{state}");
}

/// Serve starts its sync thread from gy.toml's remote (n-9f9d): with the
/// marker gone but gy.toml's remote back, the first tick rebinds the copy.
#[test]
fn serve_rebinds_a_markerless_copy_from_toml_remote() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    init_remote(&remote);
    let fx = fixture();
    write_toml(&fx, &format!("file://{}", remote.display()));
    fx.seed(&[common::criterion("0001", "an ac")]);
    front_sync(&fx);
    std::fs::remove_file(fx.ledger().join("remote")).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_gy"))
        .current_dir(&fx.root)
        .env("XDG_DATA_HOME", &fx.data)
        .env("GY_ACTOR", "piko")
        .arg("serve")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while !fx.ledger().join("remote").is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "serve never rebound the copy"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    let _ = child.kill();
    let _ = child.wait();
}

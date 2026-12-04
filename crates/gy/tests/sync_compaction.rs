#![cfg(unix)]

mod common;
use common::{Fixture, fixture, ident, stderr, stdout};
use gy_ledger::{CriterionAdd, FileStore, Operation, Repository};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

const SYNC: &[&str] = &["remote", "sync"];

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    stdout(&output)
}

fn shared_copy() -> (Fixture, std::path::PathBuf) {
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
    let output = fx.run(SYNC);
    assert!(output.status.success(), "{}", stderr(&output));
    (fx, remote)
}

fn executable(path: &Path, script: &str) {
    std::fs::write(path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Reduce the threshold by scaling nonzero sizes in Git's stdout. All object
/// operations go through the real Git, except where an older Git is simulated.
fn traced_git(fx: &Fixture, args: &[&str], mode: &str) -> Command {
    let bin = fx.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    executable(
        &bin.join("git"),
        r#"#!/bin/sh
test "$1" = "-c" && test "$2" = "gc.auto=0" || exit 99
test "$3" = "-c" && test "$4" = "maintenance.auto=false" || exit 99
shift 4
case "$1" in
  count-objects)
    echo count-objects >> "$GY_TEST_TRACE"
    if [ "$GY_TEST_PACK_MODE" != ordinary ]; then
      stats=$("$GY_TEST_GIT" "$@") || exit
      printf '%s\n' "$stats" | sed 's/^size: [1-9][0-9]*$/size: 65536/'
      exit
    fi
    ;;
  repack)
    echo repack >> "$GY_TEST_TRACE"
    if [ "$GY_TEST_PACK_MODE" = old ]; then
      echo "error: unknown option \`geometric=2'" >&2
      exit 129
    fi
    ;;
esac
exec "$GY_TEST_GIT" -c gc.auto=0 -c maintenance.auto=false "$@"
"#,
    );
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|exe| exe.is_file())
        .unwrap();
    let mut command = fx.command(args);
    command
        .env(
            "PATH",
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path))).unwrap(),
        )
        .env("GY_TEST_GIT", git)
        .env("GY_TEST_TRACE", fx.root.join("git.trace"))
        .env("GY_TEST_PACK_MODE", mode);
    command
}

fn traced_sync(fx: &Fixture, args: &[&str], mode: &str) -> Output {
    let output = traced_git(fx, args, mode).output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    output
}

fn trace(fx: &Fixture) -> String {
    std::fs::read_to_string(fx.root.join("git.trace")).unwrap()
}

fn loose_count(fx: &Fixture) -> u64 {
    git(&fx.ledger(), &["count-objects", "-v"])
        .lines()
        .find_map(|line| line.strip_prefix("count: "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn existing_copy_packs_on_its_next_sync_at_the_limit() {
    let (fx, _) = shared_copy();
    assert!(loose_count(&fx) > 0);
    let head = git(&fx.ledger(), &["rev-parse", "HEAD"]);
    let config = std::fs::read(fx.ledger().join(".git/config")).unwrap();
    let output = traced_sync(&fx, SYNC, "scale");

    assert!(stdout(&output).contains("up to date: seq 1"));
    assert_eq!(trace(&fx), "count-objects\nrepack\n");
    assert_eq!(loose_count(&fx), 0);
    assert_eq!(git(&fx.ledger(), &["rev-parse", "HEAD"]), head);
    assert_eq!(
        std::fs::read(fx.ledger().join(".git/config")).unwrap(),
        config
    );
}

#[test]
fn a_copy_below_the_limit_only_checks_the_size() {
    let (fx, _) = shared_copy();
    let count = loose_count(&fx);
    traced_sync(&fx, SYNC, "ordinary");

    assert_eq!(trace(&fx), "count-objects\n");
    assert_eq!(loose_count(&fx), count);
}

#[test]
fn unsupported_geometric_repack_is_a_warning_on_success() {
    let (fx, _) = shared_copy();
    let output = traced_sync(&fx, &["--json", "remote", "sync"], "old");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let warning = report["compaction_warning"].as_str().unwrap();
    assert!(
        warning.contains("could not pack loose objects"),
        "{warning}"
    );
    assert!(warning.contains("unknown option"), "{warning}");
    assert_eq!(trace(&fx), "count-objects\nrepack\n");

    let state = std::fs::read(fx.ledger().join("sync.state")).unwrap();
    let state: gy_ledger::SyncStatus = serde_json::from_slice(&state).unwrap();
    assert_eq!(state.last_ok_seq, Some(1));
    assert!(state.last_error.is_none());
}

#[test]
fn handover_leaves_maintenance_warnings_in_sync_log() {
    let (fx, _) = shared_copy();
    traced_sync(&fx, &["handover"], "old");

    let path = fx.ledger().join("sync.log");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let log = std::fs::read_to_string(&path).unwrap_or_default();
        if log.contains("warning: could not pack loose objects") {
            assert!(log.contains("unknown option"), "{log}");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "sync.log: {log}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn objects_left_by_a_failed_push_are_packed_once() {
    let (fx, remote) = shared_copy();
    git(&fx.ledger(), &["repack", "-ad"]);
    let head = git(&fx.ledger(), &["rev-parse", "HEAD"]);
    let hook = remote.join("hooks/pre-receive");
    executable(&hook, "#!/bin/sh\nexit 1\n");
    let store = FileStore::open_with(&fx.ledger(), |_| Some("piko".into())).unwrap();
    CriterionAdd {
        scope: "a".into(),
        title: "pending".into(),
        body: None,
    }
    .run(&mut Repository::new(store))
    .unwrap();
    assert!(!fx.run(SYNC).status.success());
    assert_eq!(git(&fx.ledger(), &["rev-parse", "HEAD"]), head);
    let abandoned = git(&fx.ledger(), &["fsck", "--no-reflogs", "--unreachable"]);
    assert!(abandoned.contains("unreachable commit"), "{abandoned}");
    assert!(abandoned.contains("unreachable blob"), "{abandoned}");

    // Abandon the refused write so the next sync has no new commit to pack.
    std::fs::remove_file(hook).unwrap();
    git(&fx.ledger(), &["checkout", "HEAD", "--", "events.jsonl"]);
    traced_sync(&fx, SYNC, "scale");
    assert_eq!(loose_count(&fx), 0);
    for line in abandoned.lines() {
        let oid = line.split_whitespace().last().unwrap();
        git(&fx.ledger(), &["cat-file", "-t", oid]);
    }
    traced_sync(&fx, SYNC, "scale");
    assert_eq!(trace(&fx), "count-objects\nrepack\ncount-objects\n");
}

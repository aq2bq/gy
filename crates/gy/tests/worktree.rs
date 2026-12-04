//! The checkout's gy.toml still selects its settings, while linked worktrees
//! use the main checkout's ledger and preserve any earlier copies.
mod common;

use common::{Fixture, fixture, id_of, stderr, stdout};
use gy_ledger::log;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", dir.join("nonexistent-git-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Worktree Test",
            "-c",
            "user.email=worktree@example.invalid",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .output()
        .unwrap();
    ok(&output);
}

fn ok(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
}

fn path(dir: &Path) -> &str {
    dir.to_str().unwrap()
}

fn worktree(root: &Path, dir: &Path) {
    git(root, &["worktree", "add", "-q", "--detach", path(dir)]);
}

fn project() -> Fixture {
    let fx = fixture();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    git(&fx.root, &["add", "gy.toml"]);
    git(&fx.root, &["commit", "-qm", "project"]);
    fx
}

fn linked_project() -> (Fixture, PathBuf) {
    let fx = project();
    let linked = fx.root.with_file_name("linked checkout");
    worktree(&fx.root, &linked);
    (fx, linked)
}

/// The previous release's hash, independent of the function being tested.
fn old_dir(fx: &Fixture, root: &Path) -> PathBuf {
    let canonical = root.canonicalize().unwrap();
    let hash = canonical
        .to_string_lossy()
        .bytes()
        .fold(0x811c9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
        });
    fx.data.join("gy").join(format!("{hash:08x}"))
}

fn add(fx: &Fixture, root: &Path, title: &str) -> String {
    let output = fx
        .command(&["criterion", "add", title])
        .current_dir(root)
        .output()
        .unwrap();
    ok(&output);
    id_of(&output)
}

#[test]
fn linked_worktrees_read_and_write_the_unchanged_main_key_without_git() {
    let (fx, linked) = linked_project();
    let second = fx.root.with_file_name("second");
    worktree(&fx.root, &second);
    let id = add(&fx, &fx.root, "in main");
    let main = old_dir(&fx, &fx.root);
    assert!(main.join(log::FILE).is_file());

    let show = fx
        .command(&["show", &id])
        .current_dir(&linked)
        .env("PATH", &fx.data)
        .output()
        .unwrap();
    ok(&show);
    assert!(stdout(&show).contains("in main"));
    assert!(stderr(&show).is_empty());

    let write = fx
        .command(&["criterion", "add", "in worktree"])
        .current_dir(&linked)
        .env("PATH", &fx.data)
        .output()
        .unwrap();
    ok(&write);
    let worktree_id = id_of(&write);
    for dir in [&fx.root, &second] {
        let show = fx
            .command(&["show", &worktree_id])
            .current_dir(dir)
            .output()
            .unwrap();
        ok(&show);
        assert!(stdout(&show).contains("in worktree"));
    }
    assert_eq!(fs::read_dir(fx.data.join("gy")).unwrap().count(), 1);
}

#[test]
fn a_separate_clone_still_uses_its_own_key() {
    let (fx, linked) = linked_project();
    let clone = fx.root.with_file_name("clone");
    git(&linked, &["clone", "-q", path(&fx.root), path(&clone)]);
    add(&fx, &linked, "main ledger");
    add(&fx, &clone, "clone ledger");
    assert!(old_dir(&fx, &fx.root).join(log::FILE).is_file());
    assert!(old_dir(&fx, &clone).join(log::FILE).is_file());
    assert!(!old_dir(&fx, &linked).exists());
    assert_eq!(fs::read_dir(fx.data.join("gy")).unwrap().count(), 2);
}

#[test]
fn a_config_below_the_root_uses_the_same_relative_path_in_main() {
    let (fx, linked) = linked_project();
    let pkg = fx.root.join("pkg");
    let linked_pkg = linked.join("pkg");
    for dir in [&pkg, &linked_pkg] {
        fs::create_dir(dir).unwrap();
    }
    fs::write(pkg.join("gy.toml"), "[scopes.a]\n").unwrap();
    fs::write(linked_pkg.join("gy.toml"), "[scopes.worktree]\n").unwrap();
    let id = add(&fx, &linked_pkg, "in package");
    let read = fx
        .command(&["show", "--full", &id])
        .current_dir(&pkg)
        .output()
        .unwrap();
    ok(&read);
    assert!(stdout(&read).contains("in package"));
    assert!(stdout(&read).contains("worktree"));
    assert!(old_dir(&fx, &pkg).join(log::FILE).is_file());
    assert!(!old_dir(&fx, &linked_pkg).exists());
    assert!(!old_dir(&fx, &fx.root).exists());
}

#[test]
fn the_nearest_git_boundary_takes_precedence_even_inside_a_linked_worktree() {
    let (fx, linked) = linked_project();
    let nested = linked.join("nested");
    fs::create_dir(&nested).unwrap();
    git(&nested, &["init", "-q"]);
    let no_config = fx
        .command(&["show", "n-0000"])
        .current_dir(&nested)
        .output()
        .unwrap();
    assert!(!no_config.status.success());
    assert!(stderr(&no_config).contains("no gy.toml found"));
    fs::write(nested.join("gy.toml"), "[scopes.a]\n").unwrap();
    add(&fx, &nested, "nested ledger");
    assert!(old_dir(&fx, &nested).join(log::FILE).is_file());
    assert!(!old_dir(&fx, &fx.root).exists());
}

#[test]
fn bare_repository_worktrees_share_the_bare_repository_key() {
    let fx = project();
    let bare = fx.root.with_file_name("bare.git");
    git(&fx.root, &["clone", "-q", "--bare", ".", path(&bare)]);
    let one = fx.root.with_file_name("one");
    let two = fx.root.with_file_name("two");
    worktree(&bare, &one);
    worktree(&bare, &two);
    let id = add(&fx, &one, "in bare worktree");
    let read = fx
        .command(&["show", &id])
        .current_dir(&two)
        .output()
        .unwrap();
    ok(&read);
    assert!(stdout(&read).contains("in bare worktree"));
    assert!(old_dir(&fx, &bare).join(log::FILE).is_file());
    assert_eq!(fs::read_dir(fx.data.join("gy")).unwrap().count(), 1);
}

#[test]
fn a_submodule_and_worktrees_with_unverifiable_main_roots_keep_the_old_keys() {
    let (fx, linked) = linked_project();
    git(
        &linked,
        &["submodule", "add", "-q", path(&fx.root), "module"],
    );
    let module = linked.join("module");
    let module_linked = fx.root.with_file_name("module-linked");
    worktree(&module, &module_linked);

    let separate = fx.root.with_file_name("separate");
    let admin = fx.root.with_file_name("separate.git");
    git(
        &fx.root,
        &[
            "clone",
            "-q",
            "--separate-git-dir",
            path(&admin),
            ".",
            path(&separate),
        ],
    );
    let separate_linked = fx.root.with_file_name("separate-linked");
    worktree(&separate, &separate_linked);
    for dir in [&module, &module_linked, &separate, &separate_linked] {
        let id = add(&fx, dir, "in its original ledger");
        let read = fx
            .command(&["show", &id])
            .current_dir(dir)
            .output()
            .unwrap();
        ok(&read);
        assert!(stderr(&read).is_empty());
        assert!(old_dir(&fx, dir).join(log::FILE).is_file());
    }
    assert!(!old_dir(&fx, &fx.root).exists());
}

fn assert_warning(output: &Output, old: &Path, current: &Path) {
    ok(output);
    let warning = stderr(output);
    assert!(
        warning.contains("warning: old worktree ledger"),
        "{warning}"
    );
    assert!(warning.contains(path(old)), "{warning}");
    assert!(warning.contains(path(current)), "{warning}");
}

#[test]
fn old_local_rows_are_checked_by_content_and_kept_in_place() {
    let (fx, linked) = linked_project();
    let id = add(&fx, &fx.root, "main write");
    let main = old_dir(&fx, &fx.root);
    let old = old_dir(&fx, &linked);
    fs::create_dir(&old).unwrap();
    fs::copy(main.join(log::FILE), old.join(log::FILE)).unwrap();
    let show = || {
        fx.command(&["show", &id])
            .current_dir(&linked)
            .output()
            .unwrap()
    };
    let identical = show();
    ok(&identical);
    assert!(stderr(&identical).is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let log = old.join(log::FILE);
        let permissions = fs::metadata(&log).unwrap().permissions();
        fs::set_permissions(&log, fs::Permissions::from_mode(0o000)).unwrap();
        // A cached check needs the old log's metadata but cannot open it.
        // Root can still read it, so the no-Git test checks the cache there.
        if fs::read(&log).is_err() {
            let cached = show();
            ok(&cached);
            assert!(stderr(&cached).is_empty(), "{}", stderr(&cached));
            add(&fx, &fx.root, "appended to main");
            let cached = show();
            ok(&cached);
            assert!(stderr(&cached).is_empty(), "{}", stderr(&cached));
        }
        fs::set_permissions(&log, permissions).unwrap();
    }

    let unrelated = fixture();
    add(
        &unrelated,
        &unrelated.root,
        "old-only write with the same seq",
    );
    let old_only = fs::read(unrelated.ledger().join(log::FILE)).unwrap();
    fs::write(old.join(log::FILE), &old_only).unwrap();
    let first = show();
    assert_warning(&first, &old, &main);
    assert!(stdout(&first).contains("main write"));
    assert_warning(&show(), &old, &main);
    assert_eq!(fs::read(old.join(log::FILE)).unwrap(), old_only);
}

#[test]
fn old_remote_rows_warn_until_pushed_and_a_confirmed_copy_skips_the_probe() {
    let (fx, linked) = linked_project();
    let id = add(&fx, &fx.root, "already pushed");
    let main = old_dir(&fx, &fx.root);
    let old = old_dir(&fx, &linked);
    fs::create_dir(&old).unwrap();
    fs::copy(main.join(log::FILE), old.join(log::FILE)).unwrap();
    let bare = fx.root.with_file_name("ledger.git");
    git(&fx.root, &["init", "-q", "--bare", path(&bare)]);
    git(&old, &["init", "-q", "-b", "main"]);
    git(&old, &["remote", "add", "origin", path(&bare)]);
    git(&old, &["add", log::FILE]);
    git(&old, &["commit", "-qm", "original log"]);
    git(&old, &["push", "-qu", "origin", "main"]);

    add(&fx, &fx.root, "still needs a push");
    fs::copy(main.join(log::FILE), old.join(log::FILE)).unwrap();
    let show = || {
        fx.command(&["show", &id])
            .current_dir(&linked)
            .output()
            .unwrap()
    };
    assert_warning(&show(), &old, &main);

    git(&old, &["add", log::FILE]);
    git(&old, &["commit", "-qm", "push has not happened"]);
    assert_warning(&show(), &old, &main);

    git(&old, &["push", "-q", "origin", "main"]);
    let pushed = show();
    ok(&pushed);
    assert!(stderr(&pushed).is_empty());
    let cached = fx
        .command(&["show", &id])
        .current_dir(&linked)
        .env("PATH", &fx.data)
        .output()
        .unwrap();
    ok(&cached);
    assert!(stderr(&cached).is_empty(), "{}", stderr(&cached));
}

#[test]
fn a_worktree_with_no_remote_cannot_disable_sharing_on_the_main_ledger() {
    let (fx, linked) = linked_project();
    let id = add(&fx, &fx.root, "shared write");
    let marker = old_dir(&fx, &fx.root).join("remote");
    let remote = "file:///tmp/nonexistent-gy-remote";
    fs::write(&marker, remote).unwrap();
    for args in [
        vec!["show", &id],
        vec!["remote", "set", remote],
        vec!["remote", "join"],
    ] {
        let read = fx.command(&args).current_dir(&linked).output().unwrap();
        assert!(!read.status.success());
        assert!(stderr(&read).contains("Update gy.toml to match the main worktree"));
        assert_eq!(fs::read_to_string(&marker).unwrap(), remote);
    }

    let read = fx.run(&["show", &id]);
    ok(&read);
    assert!(stderr(&read).contains("stopped syncing"));
    assert!(!marker.exists());
}

mod common;

use common::{fixture, id_of, stderr, stdout};
use std::fs;
use std::process::Command;

#[test]
fn the_scope_is_appended_byte_for_byte_and_immediately_usable() {
    for ending in ["", "\n"] {
        let fx = fixture();
        let remote = fx.data.join("remote.git");
        let init = Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&remote)
            .output()
            .unwrap();
        assert!(init.status.success(), "{}", stderr(&init));
        let path = fx.root.join("gy.toml");
        let before = format!(
            "# 手書きの設定\noutput = \"docs\"\nremote = \"file://{}\"\n\n[scopes.b]\n[scopes.a] # keep{ending}",
            remote.display()
        );
        fs::write(&path, &before).unwrap();

        let added = fx.run_without_actor(&["scope", "add", "new_3-dev"]);
        assert!(added.status.success(), "{}", stderr(&added));
        assert_eq!(stdout(&added), "Added scope new_3-dev to gy.toml.\n");
        assert!(stderr(&added).is_empty());
        assert!(!fx.ledger().exists());
        assert_eq!(
            fs::read(&path).unwrap(),
            format!("{}\n[scopes.new_3-dev]\n", before.trim_end_matches('\n')).as_bytes()
        );

        let criterion = fx.run(&["criterion", "add", "a criterion", "--scope", "new_3-dev"]);
        assert!(criterion.status.success(), "{}", stderr(&criterion));
        let need = fx.run(&[
            "need",
            "add",
            "use the new scope",
            "--scope",
            "new_3-dev",
            "--targets",
            &id_of(&criterion),
        ]);
        assert!(need.status.success(), "{}", stderr(&need));
        let list = fx.run(&["list", "--scope", "new_3-dev"]);
        assert!(list.status.success(), "{}", stderr(&list));
        let listed = stdout(&list);
        let id = id_of(&need);
        assert!(!id.is_empty() && listed.contains(&id), "{listed}");
        assert!(listed.contains("use the new scope"), "{listed}");
    }
}

#[test]
fn a_remote_does_not_make_scope_add_create_or_reconcile_a_ledger() {
    let fx = fixture();
    let path = fx.root.join("gy.toml");
    let before = "remote = \"file:///nonexistent/ledger.git\"\n[scopes.a]\n";
    fs::write(&path, before).unwrap();

    let added = fx.run_without_actor(&["scope", "add", "b"]);
    assert!(added.status.success(), "{}", stderr(&added));
    assert!(!fx.ledger().exists());

    fx.seed(&[common::need("0001", "an existing need")]);
    let ledger = fx.ledger();
    let marker = ledger.join("remote");
    fs::write(&marker, "file:///nonexistent/other.git").unwrap();
    let log = ledger.join(gy_ledger::log::FILE);
    let events = fs::read(&log).unwrap();

    let added = fx.run_without_actor(&["scope", "add", "c"]);
    assert!(added.status.success(), "{}", stderr(&added));
    assert!(stderr(&added).is_empty());
    assert_eq!(fs::read(&log).unwrap(), events);
    assert_eq!(
        fs::read_to_string(&marker).unwrap(),
        "file:///nonexistent/other.git"
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!("{before}[scopes.b]\n[scopes.c]\n")
    );
}

#[test]
fn an_existing_scope_is_found_by_its_parsed_name() {
    let fx = fixture();
    let path = fx.root.join("gy.toml");
    let before = b"# [scopes.b]\n[scopes.\"a\"]\n";
    fs::write(&path, before).unwrap();

    let existing = fx.run_without_actor(&["scope", "add", "a"]);
    assert!(existing.status.success(), "{}", stderr(&existing));
    assert_eq!(
        stdout(&existing),
        "Scope a already exists in gy.toml. Nothing was written.\n"
    );
    assert_eq!(fs::read(&path).unwrap(), before);

    for (created, args) in [
        (true, ["--json", "scope", "add", "b"]),
        (false, ["scope", "add", "b", "--json"]),
    ] {
        let result = fx.run_without_actor(&args);
        assert!(result.status.success(), "{}", stderr(&result));
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json, serde_json::json!({"scope": "b", "created": created}));
    }
    assert_eq!(
        fs::read(&path).unwrap(),
        b"# [scopes.b]\n[scopes.\"a\"]\n[scopes.b]\n"
    );
    assert!(!fx.ledger().exists());
}

#[test]
fn invalid_names_and_missing_configuration_leave_the_repository_alone() {
    let fx = fixture();
    let path = fx.root.join("gy.toml");
    let before = fs::read(&path).unwrap();
    for name in ["bad.name", ""] {
        let invalid = fx.run_without_actor(&["scope", "add", name]);
        assert_eq!(invalid.status.code(), Some(2));
        assert!(stderr(&invalid).contains("scope names take A-Za-z0-9_- only"));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    fs::remove_file(&path).unwrap();
    fs::create_dir(fx.root.join(".git")).unwrap();
    let missing = fx.run_without_actor(&["scope", "add", "a"]);
    assert_eq!(missing.status.code(), Some(2));
    assert!(stderr(&missing).contains("gy init <scope>"));
    assert!(!path.exists());
    assert!(!fx.ledger().exists());
}

#[test]
fn an_inline_scopes_table_is_preserved_when_adding_would_break_it() {
    let fx = fixture();
    let path = fx.root.join("gy.toml");
    let before = b"scopes = { a = {}, b = {} }\n";
    fs::write(&path, before).unwrap();

    let refused = fx.run_without_actor(&["scope", "add", "c"]);
    assert_eq!(refused.status.code(), Some(2));
    let error = stderr(&refused);
    assert!(error.contains("inline table"), "{error}");
    assert!(error.contains("[scopes.<name>]"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), before);

    let existing = fx.run_without_actor(&["scope", "add", "a"]);
    assert!(existing.status.success(), "{}", stderr(&existing));
    assert!(stdout(&existing).contains("Nothing was written."));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_scope_can_be_added_after_other_extensible_toml_forms() {
    for before in ["[scopes]\na = {}\n", "scopes.a = {}\n"] {
        let fx = fixture();
        let path = fx.root.join("gy.toml");
        fs::write(&path, before).unwrap();
        let added = fx.run_without_actor(&["scope", "add", "b"]);
        assert!(added.status.success(), "{}", stderr(&added));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{before}[scopes.b]\n")
        );
    }
}

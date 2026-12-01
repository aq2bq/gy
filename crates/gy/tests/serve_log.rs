//! ac-0dbb (3): a reading answer that fails writes one line to gy serve's log.
//! The log is stderr, so the test starts the real server, asks a question the
//! broken ledger cannot answer, and reads what the server printed (r-44c7).
mod common;

use common::fixture;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};

/// A ledger with one write, then a log line no event can be read from: the
/// server still starts (it only needs the log to exist), but a request that
/// opens the ledger fails.
fn broken_ledger() -> common::Fixture {
    let fx = fixture();
    let written = fx.run(&["criterion", "add", "a check"]);
    assert!(written.status.success(), "{}", common::stderr(&written));
    let data = fx.data.join("gy");
    let ledger = std::fs::read_dir(&data)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .expect("the ledger directory");
    let mut log = std::fs::OpenOptions::new()
        .append(true)
        .open(ledger.join("events.jsonl"))
        .unwrap();
    writeln!(log, "not an event").unwrap();
    fx
}

/// The server, its URL, and the two pipes.
fn serve(fx: &common::Fixture) -> (Child, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gy"))
        .current_dir(&fx.root)
        .env("XDG_DATA_HOME", &fx.data)
        .env_remove("GY_ACTOR")
        .arg("serve")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    let url = said
        .split_whitespace()
        .find(|word| word.starts_with("http://"))
        .unwrap_or_else(|| panic!("the server printed no url: {said}"))
        .to_string();
    (child, url)
}

/// One GET's status line, and the server closes the connection after it.
fn ask(url: &str, path: &str) -> String {
    response(url, path)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string()
}

fn response(url: &str, path: &str) -> String {
    let host = url
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();
    let mut stream = TcpStream::connect(&host).unwrap();
    write!(stream, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

/// The one line the server wrote about `path`.
fn lines_about(log: &str, path: &str) -> Vec<String> {
    log.lines()
        .filter(|line| line.contains(path))
        .map(str::to_string)
        .collect()
}

#[test]
fn a_failed_answer_writes_one_line_to_the_log() {
    let fx = broken_ledger();
    let (mut child, url) = serve(&fx);
    let status = ask(&url, "/api/overview");
    let _ = child.kill();
    let output = child.wait_with_output().unwrap();
    let log = String::from_utf8_lossy(&output.stderr).into_owned();

    assert!(status.contains(" 500 "), "the answer was {status:?}");
    let lines = lines_about(&log, "/api/overview");
    assert_eq!(lines.len(), 1, "the log said {log:?}");
    assert!(lines[0].contains("500"), "the line was {:?}", lines[0]);
}

/// A question that answers writes nothing but its arrival line: the log stays
/// quiet, so a reader is not sent looking for a failure that did not happen.
#[test]
fn an_answered_question_writes_no_failure_line() {
    let fx = fixture();
    let written = fx.run(&["criterion", "add", "a check"]);
    assert!(written.status.success(), "{}", common::stderr(&written));
    let (mut child, url) = serve(&fx);
    let status = ask(&url, "/api/overview");
    let _ = child.kill();
    let output = child.wait_with_output().unwrap();
    let log = String::from_utf8_lossy(&output.stderr).into_owned();

    assert!(status.contains(" 200 "), "the answer was {status:?}");
    assert!(lines_about(&log, "no answer").is_empty(), "{log:?}");
    assert!(lines_about(&log, "/api/overview:").is_empty(), "{log:?}");
}

#[cfg(unix)]
mod first_clone {
    use super::{common, fixture, response, serve};
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Read};
    use std::path::Path;
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::Duration;

    const HISTORY: &str = "/api/history?limit=10";

    fn sync(fx: &common::Fixture, remote: &Path) {
        fs::write(
            fx.root.join("gy.toml"),
            format!("remote = \"file://{}\"\n\n[scopes.a]\n", remote.display()),
        )
        .unwrap();
        let out = fx
            .command(&["remote", "sync"])
            .env("GIT_AUTHOR_NAME", "peer")
            .env("GIT_AUTHOR_EMAIL", "peer@example.com")
            .env("GIT_COMMITTER_NAME", "peer")
            .env("GIT_COMMITTER_EMAIL", "peer@example.com")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", common::stderr(&out));
    }

    fn seed_peer(peer: &common::Fixture) {
        for seq in 1..66 {
            let out = peer.run(&["criterion", "add", &format!("peer record {seq}")]);
            assert!(out.status.success(), "{}", common::stderr(&out));
        }
        // Keep a snapshot writer inside write(2) until the reader drains its pipe.
        let body = peer.root.join("body.md");
        fs::write(&body, vec![b'x'; 4 * 1024 * 1024]).unwrap();
        let out = peer.run(&[
            "criterion",
            "add",
            "peer record 66",
            "--body-file",
            body.to_str().unwrap(),
        ]);
        assert!(out.status.success(), "{}", common::stderr(&out));
    }

    enum FirstRead {
        Writing,
        Answer(String),
    }

    // Pause the first cold open after it has opened the PID-named temporary
    // and started writing. Move the pipe out of the second opener's way, so
    // its real snapshot write and rename finish before the first can rename.
    fn overlapping_history_read(url: &str, temporary: &Path) -> String {
        assert!(
            Command::new("mkfifo")
                .arg(temporary)
                .status()
                .unwrap()
                .success()
        );
        let (progress, step) = mpsc::channel();
        let (resume, drain) = mpsc::channel();
        std::thread::scope(|threads| {
            let writing = progress.clone();
            threads.spawn(move || {
                let mut pipe = File::open(temporary).unwrap();
                if pipe.read_exact(&mut [0]).is_ok() {
                    writing.send(FirstRead::Writing).unwrap();
                    drain.recv().unwrap();
                    io::copy(&mut pipe, &mut io::sink()).unwrap();
                }
            });
            threads.spawn(move || {
                progress
                    .send(FirstRead::Answer(response(url, HISTORY)))
                    .unwrap()
            });
            match step.recv_timeout(Duration::from_secs(10)).unwrap() {
                FirstRead::Writing => {
                    fs::rename(temporary, temporary.with_extension("paused")).unwrap();
                    let other = response(url, "/api/history?limit=1");
                    let name_used = !temporary.exists();
                    resume.send(()).unwrap();
                    let FirstRead::Answer(answer) =
                        step.recv_timeout(Duration::from_secs(10)).unwrap()
                    else {
                        unreachable!("only one writer is held")
                    };
                    assert!(
                        other.starts_with("HTTP/1.1 200 ") && name_used,
                        "second opener: {other}"
                    );
                    answer
                }
                FirstRead::Answer(answer) => {
                    // An opener using its own temporary path never writes to the pipe.
                    drop(OpenOptions::new().write(true).open(temporary).unwrap());
                    answer
                }
            }
        })
    }

    #[test]
    fn history_stays_readable_after_the_first_remote_clone() {
        let fx = fixture();
        let ledger = fx.ledger();
        fs::create_dir_all(&ledger).unwrap();
        let (mut child, url) = serve(&fx);
        let before = response(&url, HISTORY);
        // Exercise the directory-absent phase independently of the cold open.
        let empty_copy = ledger.with_extension("empty");
        fs::rename(&ledger, &empty_copy).unwrap();
        let gap = response(&url, "/api/history?limit=10&at=0");
        fs::rename(empty_copy, &ledger).unwrap();

        let peer = fixture();
        let remote = peer.root.join("remote.git");
        assert!(
            Command::new("git")
                .args(["init", "--bare", "-q"])
                .arg(&remote)
                .status()
                .unwrap()
                .success()
        );
        seed_peer(&peer);
        sync(&peer, &remote);
        sync(&fx, &remote);
        let seen = response(&url, "/api/wait?after=0");
        let temporary = ledger.join(format!(".snapshot.{}.tmp", child.id()));
        let during = overlapping_history_read(&url, &temporary);
        let after = response(&url, HISTORY);
        let _ = child.kill();
        let log = common::stderr(&child.wait_with_output().unwrap());

        for empty in [before, gap] {
            assert!(
                empty.starts_with("HTTP/1.1 200 ") && empty.contains("\"total\":0"),
                "{empty}"
            );
        }
        assert!(seen.contains("\"seq\":66"), "watch saw {seen}");
        assert!(
            after.starts_with("HTTP/1.1 200 ") && after.contains("\"total\":66"),
            "{after}"
        );
        assert!(
            during.starts_with("HTTP/1.1 200 "),
            "history during snapshot creation:\n{during}\nserver log:\n{log}"
        );
    }
}

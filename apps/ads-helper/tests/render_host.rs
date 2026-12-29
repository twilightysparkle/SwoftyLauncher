//! `swofty-ads render`, the Linux render process, run as the render service runs it. CI has no display, so these check
//! how the process starts and ends, and that a failing WebKitGTK becomes `unavailable` on a clean stdout.
#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-render-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn host(data: &Path, stdin: Stdio) -> Child {
    Command::new(env!("CARGO_BIN_EXE_swofty-ads"))
        .args(["render", "--data"])
        .arg(data)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("GDK_BACKEND", "x11")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn start_line(root: &Path, parent: u32) -> String {
    format!(
        "{}\n",
        serde_json::json!({"op": "start", "root": root, "page": "index.html", "input": {}, "start": 0, "parent": parent})
    )
}

fn wait(child: &mut Child, limit: Duration) -> Option<ExitStatus> {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

/// Every stdout line the process writes until it closes stdout, or until `limit`.
fn lines(child: &mut Child, limit: Duration) -> Vec<String> {
    let stdout = child.stdout.take().unwrap();
    let (send, got) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let until = Instant::now() + limit;
    let mut out = Vec::new();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match got.recv_timeout(left) {
            Ok(line) => out.push(line),
            Err(_) => return out,
        }
    }
}

#[test]
fn the_host_ends_when_its_input_closes() {
    let dir = temp("closed");
    let mut child = host(&dir, Stdio::null());
    let status = wait(&mut child, Duration::from_secs(10)).expect("the host outlived its closed input");
    assert_eq!(status.code(), Some(0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_host_ends_when_its_parent_is_not_the_launcher() {
    let dir = temp("parent");
    let mut child = host(&dir, Stdio::piped());
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(start_line(&dir, 1).as_bytes()).unwrap();
    let status =
        wait(&mut child, Duration::from_secs(10)).expect("the host ran for a parent that isn't its own");
    assert_eq!(status.code(), Some(0));
    assert!(lines(&mut child, Duration::from_secs(1)).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_display_the_host_says_it_is_unavailable() {
    let dir = temp("unavailable");
    let mut child = host(&dir, Stdio::piped());
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(start_line(&dir, std::process::id()).as_bytes())
        .unwrap();
    let out = lines(&mut child, Duration::from_secs(30));
    assert_eq!(out.len(), 1, "{out:?}");
    let event: serde_json::Value = serde_json::from_str(&out[0]).unwrap();
    assert_eq!(event["ev"], "unavailable", "{event}");
    assert!(
        event["why"].as_str().unwrap().starts_with("GTK didn't start"),
        "{event}"
    );
    let status = wait(&mut child, Duration::from_secs(10)).expect("the host kept running");
    assert_eq!(status.code(), Some(0));
    drop(stdin);
    let _ = std::fs::remove_dir_all(dir);
}

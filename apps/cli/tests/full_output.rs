//! A wrapper whose log is on a full drive: it must not panic over the message and lose why it stopped.
#![cfg(target_os = "linux")]

use std::process::{Command, Stdio};

#[test]
fn an_error_that_cannot_be_written_still_gives_its_reason_in_the_exit_code() {
    let data = std::env::temp_dir().join(format!("swofty-cli-full-{}", std::process::id()));
    std::fs::remove_dir_all(&data).ok();
    let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_swofty"))
        .arg("--data-dir")
        .arg(&data)
        .args(["--game", "overcooked_2", "run"])
        .stdout(Stdio::null())
        .stderr(full)
        .status()
        .unwrap();
    std::fs::remove_dir_all(&data).ok();
    assert_eq!(
        status.code(),
        Some(i32::from(swofty_core::diagnostics::launch::DRIVE_FULL_EXIT))
    );
}

use std::io::{Cursor, Seek, SeekFrom, Write};

use super::*;

fn padded(head: &str, tail: &str, filler: usize) -> Vec<u8> {
    let mut log = head.to_owned();
    for i in 0..filler {
        log.push_str(&format!(
            "2026-11-25 10:00:00.000 [1] [overlay] filler line {i}\n"
        ));
    }
    log.push_str(tail);
    log.into_bytes()
}

#[test]
fn crash_lines_past_the_cap_are_read() {
    let log = padded("2026-11-25 09:00:00.000 [1] [system] boot\n", GPU, 4000);
    let text = read_head_and_tail(Cursor::new(log.clone()), log.len() as u64 / 2, 1024).unwrap();
    assert!(text.len() < log.len());
    assert!(gpu_removed(&ev(&text, &["F1_25.exe"])));
}

#[test]
fn boot_lines_before_the_cap_are_kept() {
    let log = padded("2026-11-25 09:00:00.000 [1] [system] boot\n", GPU, 4000);
    let text = read_head_and_tail(Cursor::new(log.clone()), log.len() as u64 / 2, 1024).unwrap();
    assert!(text.starts_with("2026-11-25 09:00:00.000 [1] [system] boot\n"));
    assert!(text.contains("were not read"));
}

#[test]
fn a_log_under_the_cap_is_read_whole() {
    let log = padded("a\n", "b\n", 10);
    let text = read_head_and_tail(Cursor::new(log.clone()), log.len() as u64, 8).unwrap();
    assert_eq!(text.as_bytes(), &log[..]);
}

#[test]
fn a_huge_log_is_copied_without_its_middle() {
    let dir = std::env::temp_dir().join(format!("swofty-huge-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (from, to) = (dir.join("loader.log"), dir.join("kept.log"));
    let mut file = std::fs::File::create(&from).unwrap();
    file.write_all(b"[core] first line\n").unwrap();
    file.seek(SeekFrom::Start(3 * READ_CAP)).unwrap();
    file.write_all(b"\n[core] last line\n").unwrap();
    drop(file);

    copy_capped(&from, &to).unwrap();

    let kept = std::fs::read_to_string(&to).unwrap();
    assert!(kept.len() as u64 <= READ_CAP + 200);
    assert!(kept.starts_with("[core] first line\n"));
    assert!(kept.contains("were not read"));
    assert!(kept.ends_with("[core] last line\n"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_small_log_is_copied_as_it_is() {
    let dir = std::env::temp_dir().join(format!("swofty-small-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (from, to) = (dir.join("loader.log"), dir.join("kept.log"));
    std::fs::write(&from, b"one\ntwo\n").unwrap();
    copy_capped(&from, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), b"one\ntwo\n");
    std::fs::remove_dir_all(&dir).ok();
}

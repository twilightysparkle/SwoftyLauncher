use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::pictures::Pictures;
use super::sync::Picture;

const SILENT: &str = "/3";
const GONE: &str = "/5";
const LISTED: usize = 30;

/// Serves pictures on this PC. [`GONE`] is a 404, and [`SILENT`] gets no answer until `let_go`.
struct Server {
    base: String,
    asked: Arc<Mutex<Vec<String>>>,
    let_go: Arc<AtomicBool>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::<Mutex<Vec<String>>>::default();
        let let_go = Arc::<AtomicBool>::default();
        let (seen, free) = (asked.clone(), let_go.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, free) = (seen.clone(), free.clone());
                std::thread::spawn(move || answer(stream, &seen, &free));
            }
        });
        Self { base, asked, let_go }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(mut stream: TcpStream, asked: &Mutex<Vec<String>>, let_go: &AtomicBool) {
    let mut request = Vec::new();
    let mut byte = [0];
    while !request.ends_with(b"\r\n\r\n") {
        if !matches!(stream.read(&mut byte), Ok(1)) {
            return;
        }
        request.push(byte[0]);
    }
    let request = String::from_utf8_lossy(&request);
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    asked.lock().unwrap().push(path.clone());
    if path == SILENT {
        while !let_go.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
        return;
    }
    let status = if path == GONE { "404 Not Found" } else { "200 OK" };
    let body = b"\x89PNG";
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).ok();
    stream.write_all(body).ok();
}

/// Loads `wanted` as the Addon Browser does, and sends the address of each picture once it could be shown.
fn load(cache: PathBuf, wanted: Vec<Picture>) -> Receiver<String> {
    let (shown, seen) = channel();
    std::thread::spawn(move || {
        let pictures = Arc::<Pictures<_>>::default();
        pictures.add(wanted, None);
        loop {
            for hand in pictures.hire(Instant::now()) {
                let (work, cache) = (pictures.clone(), cache.clone());
                std::thread::spawn(move || work.work(hand, |p, attempt| p.load(&cache, attempt)));
            }
            std::thread::sleep(Duration::from_millis(10));
            let (arrived, done) = pictures.arrived();
            for (picture, _) in arrived {
                shown.send(picture.url().to_owned()).ok();
            }
            if done {
                return;
            }
        }
    });
    seen
}

fn cache(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("swofty-pictures-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

fn listed(base: &str) -> Vec<Picture> {
    (0..LISTED)
        .map(|n| Picture::Icon(format!("{base}/{n}")))
        .collect()
}

fn remove(dir: &Path) {
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_picture_that_never_answers_holds_up_no_other() {
    let server = Server::start();
    let dir = cache("silent");
    let shown = load(dir.clone(), listed(&server.base));
    let end = Instant::now() + Duration::from_secs(5);
    let mut there = BTreeSet::new();
    while there.len() < LISTED - 2
        && let Ok(url) = shown.recv_timeout(end.saturating_duration_since(Instant::now()))
    {
        there.insert(url);
    }
    server.let_go.store(true, Ordering::Relaxed);
    assert_eq!(
        there.len(),
        LISTED - 2,
        "every picture but the silent and the missing one is there while the silent one is still waited for"
    );
    remove(&dir);
}

#[test]
fn a_picture_that_fails_is_asked_for_once_more_after_all_the_others() {
    let server = Server::start();
    server.let_go.store(true, Ordering::Relaxed);
    let dir = cache("failed");
    let there: Vec<String> = load(dir.clone(), listed(&server.base)).iter().collect();
    assert_eq!(there.len(), LISTED - 2);
    let asked = server.asked();
    assert_eq!(asked.len(), LISTED + 2, "{asked:?}");
    for bad in [SILENT, GONE] {
        assert_eq!(asked.iter().filter(|p| *p == bad).count(), 2, "{asked:?}");
        // The last few first tries may still be on their way to the server.
        assert!(
            asked.iter().rposition(|p| p == bad) >= Some(LISTED - 4),
            "{asked:?}"
        );
    }
    remove(&dir);
}

#[test]
fn stuck_pictures_give_their_places_to_others_up_to_a_limit() {
    let pictures = Pictures::<()>::default();
    pictures.add(listed("https://x"), None);
    let start = Instant::now();
    let after = |secs| start + Duration::from_secs(secs);
    assert_eq!(pictures.hire(start).len(), 4);
    assert_eq!(pictures.hire(after(1)).len(), 0);
    assert_eq!(pictures.hire(after(3)).len(), 4);
    assert_eq!(pictures.hire(after(6)).len(), 4);
    assert_eq!(pictures.hire(after(9)).len(), 0);
}

#[test]
fn a_picture_that_is_arriving_keeps_its_place() {
    let pictures = Pictures::<()>::default();
    pictures.add(listed("https://x"), None);
    let start = Instant::now();
    let hands = pictures.hire(start);
    pictures.work(hands[0], |_, attempt| {
        (attempt.answered)();
        // The other three are stuck by then, this one isn't.
        assert_eq!(pictures.hire(start + Duration::from_secs(9)).len(), 3);
        Some(())
    });
    assert_eq!(pictures.arrived().0.len(), 1);
}

#[test]
fn closed_pictures_ask_for_nothing_more() {
    let pictures = Pictures::<()>::default();
    pictures.add(listed("https://x"), None);
    let hand = pictures.hire(Instant::now())[0];
    pictures.close();
    pictures.work(hand, |_, _| panic!("asked for a picture after closing"));
    assert!(pictures.arrived().1);
}

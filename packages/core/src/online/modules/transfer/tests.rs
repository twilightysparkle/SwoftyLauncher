use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};

use super::*;
use crate::online::server::api::Api;

/// 1 Mbit/s.
const SLOW: usize = 125_000;
const TICK: Duration = Duration::from_millis(50);

/// The wait before a file starts over.
const RESTART: Duration = Duration::from_millis(40);

/// What the server does with one request.
#[derive(Clone, Copy)]
enum Act {
    /// Sends the rest of the file at this many bytes a second.
    Send(usize),
    /// Sends this many bytes, then nothing more on an open connection.
    Stall(usize),
    /// Sends this many bytes, then closes.
    Cut(usize),
    Status(&'static str),
}

fn bytes(n: usize) -> Vec<u8> {
    (0..n)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 7) as u8)
        .collect()
}

fn answer(c: &mut TcpStream, act: Act, file: &[u8], from: usize, ranges: bool) -> std::io::Result<()> {
    if let Act::Status(status) = act {
        return write!(
            c,
            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    let (status, range) = match from {
        0 if ranges => ("200 OK", "Accept-Ranges: bytes\r\n".to_owned()),
        0 => ("200 OK", String::new()),
        _ => (
            "206 Partial Content",
            format!(
                "Content-Range: bytes {from}-{}/{}\r\n",
                file.len() - 1,
                file.len()
            ),
        ),
    };
    let rest = &file[from..];
    write!(
        c,
        "HTTP/1.1 {status}\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n",
        rest.len()
    )?;
    match act {
        Act::Send(rate) => {
            for part in rest.chunks((rate / 20).max(1)) {
                c.write_all(part)?;
                std::thread::sleep(TICK);
            }
            Ok(())
        }
        Act::Stall(n) | Act::Cut(n) => c.write_all(&rest[..n.min(rest.len())]),
        Act::Status(_) => Ok(()),
    }
}

/// A server that does `acts` one request after another; with `ranges` it can send the rest of the file. The receiver
/// gets where each request asked to start. A stalled connection stays open until the last of `acts` is done.
fn serve(file: Vec<u8>, ranges: bool, acts: Vec<Act>) -> (Api, Receiver<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Api::with_server(&format!("http://{}", listener.local_addr().unwrap()), "tok");
    let (asked, starts) = channel();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for act in acts {
            let Ok((mut c, _)) = listener.accept() else {
                return;
            };
            let from = BufReader::new(&c)
                .lines()
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .filter_map(|l| {
                    let range = l.to_ascii_lowercase();
                    range
                        .strip_prefix("range: bytes=")?
                        .strip_suffix('-')?
                        .parse()
                        .ok()
                })
                .last()
                .unwrap_or(0);
            asked.send(from).ok();
            answer(&mut c, act, &file, if ranges { from } else { 0 }, ranges).ok();
            if matches!(act, Act::Stall(_)) {
                held.push(c);
            }
        }
    });
    (api, starts)
}

fn quick(tries: usize) -> Retry {
    Retry {
        backoff: vec![Duration::from_millis(10); tries - 1],
        ..Retry::none()
    }
}

fn limits(idle: u64, total: u64) -> Limits {
    Limits {
        connect: Duration::from_secs(5),
        idle: Duration::from_millis(idle),
        total: Duration::from_millis(total),
        restarts: [RESTART; 2],
    }
}

fn get(
    what: &str,
    api: &Api,
    file: &[u8],
    limits: Limits,
    tries: usize,
) -> (Result<Vec<u8>, ApiError>, Vec<String>) {
    let lines = RefCell::new(Vec::new());
    let sha256 = sha256_bytes(file);
    let out = |l: &str| lines.borrow_mut().push(l.to_owned());
    let got = Download::new(what, file.len() as u64, &sha256, limits, &out)
        .tried(&quick(tries), || api.file("/file"));
    (got, lines.into_inner())
}

#[test]
fn a_slow_line_takes_far_longer_than_the_standstill_limit_and_still_gets_the_file() {
    let file = bytes(3 * SLOW);
    let (api, starts) = serve(file.clone(), false, vec![Act::Send(SLOW)]);
    let watched = std::thread::spawn(|| {
        let mut seen = Vec::new();
        while seen.len() < 200 {
            std::thread::sleep(TICK);
            match progress("slow") {
                Some(at) => seen.push(at.done),
                None if seen.is_empty() => {}
                None => break,
            }
        }
        seen
    });
    let started = Instant::now();
    let (got, _) = get("slow", &api, &file, limits(1_000, 60_000), 1);
    assert!(got.unwrap() == file);
    assert!(started.elapsed() > Duration::from_millis(2_500));
    let seen = watched.join().unwrap();
    assert!(
        seen.windows(2).all(|w| w[0] <= w[1]) && seen.first() < seen.last(),
        "{seen:?}"
    );
    assert_eq!(progress("slow"), None);
    assert_eq!(starts.iter().count(), 1);
}

#[test]
fn a_stall_in_the_middle_goes_on_from_there() {
    let file = bytes(200_000);
    let (api, starts) = serve(
        file.clone(),
        true,
        vec![Act::Stall(90_000), Act::Cut(50_000), Act::Send(SLOW * 8)],
    );
    let (got, lines) = get("stall", &api, &file, limits(400, 60_000), 2);
    assert!(got.unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0, 90_000, 140_000]);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines[0].contains("failed at 0.1 of 0.2 MB (nothing arrived for 400 ms); trying again"),
        "{lines:?}"
    );
    assert!(lines[1].contains("the connection was lost"), "{lines:?}");
}

#[test]
fn a_server_without_ranges_sends_the_whole_file_again() {
    let file = bytes(200_000);
    let (api, starts) = serve(file.clone(), false, vec![Act::Stall(90_000), Act::Send(SLOW * 8)]);
    let (got, _) = get("whole", &api, &file, limits(400, 60_000), 2);
    assert!(got.unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0, 0]);
}

#[test]
fn a_server_without_ranges_is_asked_for_the_whole_file_three_times_at_most() {
    let file = bytes(200_000);
    let cut = |n: usize| Act::Cut(n * 40_000);
    let (api, starts) = serve(file.clone(), false, vec![cut(1), cut(2), cut(3), cut(4)]);
    let started = Instant::now();
    let (got, lines) = get("restarts", &api, &file, limits(2_000, 60_000), 3);
    let why = got.unwrap_err().message;
    assert!(
        why.starts_with("the download stopped at 0.1 of 0.2 MB (the connection was lost"),
        "{why}"
    );
    assert!(why.ends_with("check your internet connection"), "{why}");
    assert_eq!(starts.try_iter().collect::<Vec<_>>(), [0, 0, 0]);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(started.elapsed() >= RESTART * 2);
}

/// What a cut-off line lets through before it goes silent, as seen in players' downloads.
const CUT_OFF: usize = 20_859;

#[test]
fn tries_that_bring_new_bytes_are_not_counted() {
    let file = bytes(CUT_OFF * 12 - 1);
    let (api, starts) = serve(file.clone(), true, vec![Act::Stall(CUT_OFF); 12]);
    let (got, _) = get("resumes", &api, &file, limits(300, 60_000), 3);
    assert!(got.unwrap() == file);
    let expected: Vec<_> = (0..12).map(|n| n * CUT_OFF).collect();
    assert_eq!(starts.iter().collect::<Vec<_>>(), expected);
}

#[test]
fn eight_tries_that_bring_nothing_end_a_download_that_moves_now_and_then() {
    let file = bytes(400_000);
    let acts = [Act::Cut(20_000), Act::Cut(0)].repeat(10);
    let (api, starts) = serve(file.clone(), true, acts);
    let (got, _) = get("wasted", &api, &file, limits(2_000, 60_000), 3);
    assert!(
        got.unwrap_err()
            .message
            .starts_with("the download stopped at 0.2 of 0.4 MB")
    );
    assert_eq!(starts.try_iter().count(), 16);
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("swofty-partial-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&folder).ok();
    folder
}

fn files(folder: &Path) -> Vec<(String, u64)> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| {
            (
                f.file_name().to_string_lossy().into_owned(),
                f.metadata().unwrap().len(),
            )
        })
        .collect()
}

/// One start of the launcher that wants `file` as version 1.1 and keeps what arrives in `folder`.
fn start(what: &str, api: &Api, file: &[u8], folder: &Path) -> Result<Vec<u8>, ApiError> {
    let sha256 = sha256_bytes(file);
    Download::new(what, file.len() as u64, &sha256, limits(300, 60_000), &|_| {})
        .keeping(folder, "1.1")
        .tried(&quick(3), || api.file("/file"))
}

#[test]
fn a_cut_off_line_gets_the_file_over_two_starts_of_the_launcher() {
    let file = bytes(CUT_OFF * 10 - 1);
    let folder = folder("starts");
    let mut acts = vec![Act::Stall(CUT_OFF); 4];
    acts.extend([Act::Cut(0); 3]);
    acts.extend([Act::Stall(CUT_OFF); 6]);
    let (api, starts) = serve(file.clone(), true, acts);
    let why = start("starts", &api, &file, &folder).unwrap_err().message;
    assert!(
        why.starts_with("the download stopped at 0.1 of 0.2 MB (the connection was lost"),
        "{why}"
    );
    assert!(
        why.ends_with(
            "the next try goes on from there. If it keeps stopping, check your internet connection"
        ),
        "{why}"
    );
    let name = format!("1.1-{}", sha256_bytes(&file));
    assert_eq!(files(&folder), [(name, CUT_OFF as u64 * 4)]);
    assert!(start("starts", &api, &file, &folder).unwrap() == file);
    let expected: Vec<_> = [0, 1, 2, 3, 4, 4, 4, 4, 5, 6, 7, 8, 9]
        .map(|n| n * CUT_OFF)
        .into();
    assert_eq!(starts.iter().collect::<Vec<_>>(), expected);
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn the_partial_file_of_an_older_version_is_removed_and_not_used() {
    let (old, file) = (bytes(150_000), bytes(200_000));
    let folder = folder("older");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("1.0-{}", sha256_bytes(&old))), &old[..90_000]).unwrap();
    let (api, starts) = serve(file.clone(), true, vec![Act::Send(SLOW * 8)]);
    assert!(start("older", &api, &file, &folder).unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0]);
    let old = |(name, _): &(String, u64)| name.starts_with("1.0-");
    assert!(!files(&folder).iter().any(old));
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn a_damaged_partial_file_is_thrown_away_and_the_file_starts_over() {
    let file = bytes(200_000);
    let folder = folder("damaged");
    let kept = folder.join(format!("1.1-{}", sha256_bytes(&file)));
    std::fs::create_dir_all(&folder).unwrap();
    let mut part = file[..90_000].to_vec();
    part[40_000] ^= 1;
    std::fs::write(&kept, part).unwrap();
    let acts = vec![Act::Send(SLOW * 8), Act::Cut(50_000), Act::Send(SLOW * 8)];
    let (api, starts) = serve(file.clone(), true, acts);
    assert!(start("damaged", &api, &file, &folder).unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [90_000, 0, 50_000]);

    std::fs::write(&kept, bytes(200_001)).unwrap();
    let (api, starts) = serve(file.clone(), true, vec![Act::Send(SLOW * 8)]);
    assert!(start("damaged", &api, &file, &folder).unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0]);
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn nothing_is_kept_from_a_server_that_cannot_send_the_rest() {
    let file = bytes(200_000);
    let folder = folder("whole");
    let (api, _starts) = serve(file.clone(), false, vec![Act::Cut(90_000); 3]);
    let why = start("unkept", &api, &file, &folder).unwrap_err().message;
    assert!(why.ends_with("); check your internet connection"), "{why}");
    assert!(files(&folder).is_empty());
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn the_waits_before_a_restart_grow_and_are_spread() {
    let [first, second] = Limits::needed().restarts;
    assert_eq!((first, second), (Duration::from_secs(5), Duration::from_secs(20)));
    for wait in [first, second] {
        let spread = spread(wait);
        assert!(spread >= wait && spread < wait * 2, "{spread:?}");
    }
}

#[test]
fn parts_of_two_files_are_never_handed_out() {
    let file = bytes(200_000);
    let mut other = file.clone();
    other[150_000] ^= 1;
    let (api, starts) = serve(
        other,
        true,
        vec![
            Act::Cut(90_000),
            Act::Send(SLOW * 8),
            Act::Status("404 Not Found"),
        ],
    );
    let (got, lines) = get("mixed", &api, &file, limits(2_000, 60_000), 3);
    assert_eq!(got.unwrap_err().status, 404);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0, 90_000, 0]);
    assert!(lines[1].contains("do not go together"), "{lines:?}");
}

#[test]
fn a_line_that_stays_dead_ends_after_the_tries_and_says_how_far_it_got() {
    let file = bytes(200_000);
    let (api, starts) = serve(
        file.clone(),
        true,
        vec![
            Act::Stall(90_000),
            Act::Stall(0),
            Act::Stall(0),
            Act::Stall(0),
            Act::Stall(0),
        ],
    );
    let (got, _) = get("dead", &api, &file, limits(200, 60_000), 3);
    assert_eq!(
        got.unwrap_err().message,
        "the download stopped at 0.1 of 0.2 MB (nothing arrived for 200 ms); check your internet connection"
    );
    drop(api);
    assert_eq!(starts.try_iter().count(), 4);
}

#[test]
fn the_whole_download_has_an_end_even_while_bytes_trickle() {
    let file = bytes(200_000);
    let (api, _starts) = serve(file.clone(), true, vec![Act::Send(2_000)]);
    let started = Instant::now();
    let (got, _) = get("trickle", &api, &file, limits(1_000, 1_500), 3);
    assert!(
        got.unwrap_err()
            .message
            .contains("did not finish within 1 seconds")
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn another_place_that_only_trickles_leaves_the_server_most_of_the_time() {
    let file = bytes(100_000);
    let sha256 = sha256_bytes(&file);
    let (elsewhere, _trickle) = serve(file.clone(), true, vec![Act::Send(2_000)]);
    let (api, starts) = serve(file.clone(), true, vec![Act::Send(SLOW * 8)]);
    let mut download = Download::new("cdn", file.len() as u64, &sha256, limits(5_000, 8_000), &|_| {});
    let started = Instant::now();
    assert!(download.elsewhere(elsewhere.file("/file").unwrap()).is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(download.tried(&quick(1), || api.file("/file")).unwrap() == file);
    assert_eq!(starts.iter().collect::<Vec<_>>(), [0]);
}

#[test]
fn a_refusal_is_not_asked_again() {
    let file = bytes(1_000);
    for (status, code) in [("404 Not Found", 404), ("429 Too Many Requests", 429)] {
        let (api, starts) = serve(file.clone(), true, vec![Act::Status(status)]);
        let (got, lines) = get("refused", &api, &file, limits(1_000, 5_000), 3);
        assert_eq!(got.unwrap_err().status, code);
        assert_eq!((starts.iter().count(), lines.len()), (1, 0));
    }
}

#[test]
fn the_limits_let_a_slow_line_through_and_end_a_start() {
    let l = Limits::needed();
    assert_eq!(l.idle, Duration::from_secs(20));
    let bits = 6_800_000.0 * 8.0;
    assert!(bits / l.total.as_secs_f64() < 100_000.0);
    assert!(l.total <= Duration::from_secs(600) && Limits::spare().total <= Duration::from_secs(120));
    let at = Progress {
        done: 2_140_000,
        size: 6_800_000,
    };
    assert_eq!(at.to_string(), "2.1 of 6.8 MB");
}

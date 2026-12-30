use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};

/// What the server does with the requests of its first connection after the first; later connections answer all.
#[derive(Clone, Copy, PartialEq)]
enum First {
    Answers,
    /// Reads the next request and hangs up without an answer.
    HangsUp,
    /// Closes as soon as the first request is answered.
    Closes,
}

#[derive(Default)]
struct Seen {
    opened: AtomicUsize,
    closed: AtomicUsize,
    requests: AtomicUsize,
}

impl Seen {
    fn all(&self) -> (usize, usize) {
        (
            self.opened.load(Ordering::SeqCst),
            self.requests.load(Ordering::SeqCst),
        )
    }

    fn closed_soon(&self, count: usize) -> bool {
        (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            self.closed.load(Ordering::SeqCst) >= count
        })
    }
}

fn request(c: &mut TcpStream) -> bool {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if !c.read(&mut byte).is_ok_and(|n| n == 1) {
            return false;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length: ")?.trim().parse().ok())
        .unwrap_or(0);
    c.read_exact(&mut vec![0u8; length]).is_ok()
}

fn server(first: First) -> (String, Arc<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let seen = Arc::new(Seen::default());
    let counts = seen.clone();
    std::thread::spawn(move || {
        for c in listener.incoming() {
            let mut c = c.unwrap();
            let odd = counts.opened.fetch_add(1, Ordering::SeqCst) == 0;
            let counts = counts.clone();
            std::thread::spawn(move || {
                let mut answered = 0;
                while request(&mut c) {
                    counts.requests.fetch_add(1, Ordering::SeqCst);
                    if odd && first == First::HangsUp && answered == 1 {
                        break;
                    }
                    c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                        .ok();
                    answered += 1;
                    if odd && first == First::Closes {
                        break;
                    }
                }
                drop(c);
                counts.closed.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
    (url, seen)
}

fn pool(idle: Duration) -> &'static Pool {
    Box::leak(Box::new(Pool::new(idle)))
}

const LONG: Duration = Duration::from_secs(60);

fn read(request: RequestBuilder<WithoutBody>) -> Result<String, ureq::Error> {
    request
        .config()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .call()?
        .body_mut()
        .read_to_string()
}

#[test]
fn requests_one_after_the_other_share_a_connection() {
    let (url, seen) = server(First::Answers);
    let pool = pool(LONG);
    for _ in 0..5 {
        assert_eq!(read(pool.agent().get(&url)).unwrap(), "ok");
    }
    assert_eq!(seen.all(), (1, 5));
}

#[test]
fn an_idle_connection_is_closed_without_another_request() {
    let (url, seen) = server(First::Answers);
    let pool = pool(Duration::from_millis(300));
    read(pool.agent().get(&url)).unwrap();
    assert!(seen.closed_soon(1));
    assert!(pool.lock().is_none());
    read(pool.agent().get(&url)).unwrap();
    assert_eq!(seen.all(), (2, 2));
    assert!(seen.closed_soon(2));
}

#[test]
fn a_connection_the_server_closed_meanwhile_is_not_used() {
    let (url, seen) = server(First::Closes);
    let pool = pool(LONG);
    read(pool.agent().get(&url)).unwrap();
    assert!(seen.closed_soon(1));
    assert_eq!(read(pool.agent().get(&url)).unwrap(), "ok");
    assert_eq!(seen.all(), (2, 2));
}

#[test]
fn a_get_over_a_dead_connection_is_sent_once_more_and_a_post_is_not() {
    let (url, seen) = server(First::HangsUp);
    let get = pool(LONG);
    read(get.agent().get(&url)).unwrap();
    assert_eq!(read(get.agent().get(&url)).unwrap(), "ok");
    assert_eq!(seen.all(), (2, 3));

    let (url, seen) = server(First::HangsUp);
    let post = pool(LONG);
    read(post.agent().get(&url)).unwrap();
    assert!(post.agent().post(&url).send("x").is_err());
    assert_eq!(seen.all().0, 1);
}

fn ask(pool: &'static Pool, url: &str) -> Result<String, ureq::Error> {
    post_over(pool, url, b"what is it", |post| {
        post.config()
            .timeout_global(Some(Duration::from_secs(10)))
            .build()
    })?
    .body_mut()
    .read_to_string()
}

#[test]
fn posts_that_read_share_a_connection_and_are_sent_once_more_over_a_dead_one() {
    let (url, seen) = server(First::Answers);
    let kept = pool(LONG);
    for _ in 0..4 {
        assert_eq!(ask(kept, &url).unwrap(), "ok");
    }
    assert_eq!(seen.all(), (1, 4));

    let (url, seen) = server(First::HangsUp);
    let dead = pool(LONG);
    ask(dead, &url).unwrap();
    assert_eq!(ask(dead, &url).unwrap(), "ok");
    assert_eq!(seen.all(), (2, 3));
}

#[test]
fn a_new_connection_that_fails_is_not_tried_again() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    std::thread::spawn(move || {
        for c in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
            request(&mut c.unwrap());
        }
    });
    assert!(read(pool(LONG).agent().get(&url)).is_err());
    assert_eq!(opened.load(Ordering::SeqCst), 1);
    assert!(ask(pool(LONG), &url).is_err());
    assert_eq!(opened.load(Ordering::SeqCst), 2);
}

#[test]
fn only_our_own_server_gets_kept_connections() {
    let server = "https://api.example";
    assert!(within("https://api.example/v1/addons", server));
    assert!(within("https://api.example", server));
    assert!(!within("https://api.example.evil/v1", server));
    assert!(!within("https://cdn.example/a.png", server));
}

#[test]
fn waits_are_spread_upwards_only() {
    let waits: Vec<Duration> = (0..50).map(|_| spread(Duration::from_secs(100))).collect();
    assert!(waits.iter().all(|w| (100..130).contains(&w.as_secs())));
    assert!(waits.iter().any(|w| *w != waits[0]));
    assert_eq!(spread(Duration::ZERO), Duration::ZERO);
}

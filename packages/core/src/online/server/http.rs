//! Small helpers for the launcher's authenticated calls to its own server.

/// The host of `host[:port]` or `[v6]:port`, without brackets.
pub fn host_of(authority: &str) -> &str {
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(v6) = authority.strip_prefix('[') {
        return v6.split(']').next().unwrap_or("");
    }
    authority.split(':').next().unwrap_or("")
}

/// Whether `host` is this machine: `localhost`, 127.0.0.0/8 or ::1.
pub fn loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.to_canonical().is_loopback())
}

/// Whether a Bearer token may be sent to `server`: any https server, or a plain http one on loopback.
pub fn bearer_allowed(server: &str) -> bool {
    match server.strip_prefix("http://") {
        Some(rest) => loopback(host_of(rest.split('/').next().unwrap_or(""))),
        None => true,
    }
}

/// What a server answered: its status, its body, and how many seconds it asks to wait before the next try.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<u64>,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// One call to `url` with `method` (`GET`, `POST`, `PUT` or `DELETE`) and the body as its content type and bytes.
/// With a Bearer `token`, the call refuses plain http to anything but this machine and follows no redirect; the
/// answer's body is read up to `limit` bytes. Only a call that gets no answer fails; any status comes back.
pub fn call(
    method: &str,
    url: &str,
    token: Option<&str>,
    body: Option<(&str, &[u8])>,
    timeout: std::time::Duration,
    limit: u64,
) -> Result<Answer, String> {
    if token.is_some() && !bearer_allowed(url) {
        return Err(format!(
            "refusing to send the session token to {url} over plain http; use https"
        ));
    }
    fn dress<B>(
        request: ureq::RequestBuilder<B>,
        token: Option<&str>,
        content_type: Option<&str>,
        timeout: std::time::Duration,
    ) -> ureq::RequestBuilder<B> {
        let mut request = request.header("User-Agent", crate::catalog::agent_name());
        if let Some(token) = token {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        if let Some(content_type) = content_type {
            request = request.header("Content-Type", content_type);
        }
        request
            .config()
            .timeout_global(Some(timeout))
            .timeout_connect(Some(std::time::Duration::from_secs(10)))
            .max_redirects(if token.is_some() { 0 } else { 5 })
            .http_status_as_error(false)
            .build()
    }
    let content_type = body.map(|(t, _)| t);
    let bytes = body.map_or(&[][..], |(_, b)| b);
    let sent = match method {
        "GET" => dress(super::pool::get(url), token, None, timeout).call(),
        "DELETE" => dress(ureq::delete(url), token, None, timeout).call(),
        "PUT" => dress(ureq::put(url), token, content_type, timeout).send(bytes),
        _ => dress(ureq::post(url), token, content_type, timeout).send(bytes),
    };
    let mut response = sent.map_err(|e| format!("couldn't reach {url}: {e}"))?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    let body = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("reading the answer to {method} {url}: {e}"))?;
    Ok(Answer {
        status,
        body,
        retry_after,
    })
}

/// One field of a `multipart/form-data` body.
pub struct Field<'a> {
    pub name: &'a str,
    pub file_name: Option<&'a str>,
    pub content_type: &'a str,
    pub data: &'a [u8],
}

/// The `Content-Type` header and the body for `fields`, with a boundary no field contains.
pub fn multipart(fields: &[Field]) -> (String, Vec<u8>) {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut n = 0u32;
    let boundary = loop {
        let b = format!("swofty-{seed:x}-{}-{n}", std::process::id());
        if !fields.iter().any(|f| contains(f.data, b.as_bytes())) {
            break b;
        }
        n += 1;
    };
    let mut body = Vec::new();
    for f in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"",
                f.name
            )
            .as_bytes(),
        );
        if let Some(file) = f.file_name {
            let file = file.replace(['"', '\r', '\n'], "_");
            body.extend_from_slice(format!("; filename=\"{file}\"").as_bytes());
        }
        body.extend_from_slice(format!("\r\nContent-Type: {}\r\n\r\n", f.content_type).as_bytes());
        body.extend_from_slice(f.data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(bytes: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    /// Answers one request with `body`, packed with gzip, and gives back the request's head.
    fn serve_packed(body: Vec<u8>) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && c.read(&mut byte).is_ok_and(|n| n == 1) {
                head.push(byte[0]);
            }
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .ok();
            c.write_all(&body).ok();
            String::from_utf8_lossy(&head).to_lowercase()
        });
        (url, served)
    }

    #[test]
    fn a_packed_answer_is_unpacked_and_the_limit_counts_what_it_unpacks_to() {
        let timeout = std::time::Duration::from_secs(10);
        let list = br#"{"addons":["one","two"]}"#;
        let (url, served) = serve_packed(packed(list));
        let answer = call("GET", &url, None, None, timeout, list.len() as u64).unwrap();
        assert_eq!(answer.body, list);
        assert!(served.join().unwrap().contains("accept-encoding: gzip"));

        let bomb = packed(&vec![0u8; 20_000_000]);
        assert!(bomb.len() < 100_000);
        let (url, served) = serve_packed(bomb);
        let e = call("GET", &url, None, None, timeout, 100_000).unwrap_err();
        assert!(e.contains("reading the answer"), "{e}");
        served.join().unwrap();
    }

    #[test]
    fn names_the_host_of_an_authority() {
        assert_eq!(host_of("[::1]:8471"), "::1");
        assert_eq!(host_of("user@127.0.0.1:80"), "127.0.0.1");
    }

    #[test]
    fn builds_a_multipart_body_with_a_free_boundary() {
        let (ct, body) = multipart(&[
            Field {
                name: "meta",
                file_name: None,
                content_type: "application/json",
                data: b"{}",
            },
            Field {
                name: "lap",
                file_name: Some("a\"b.swlap"),
                content_type: "application/octet-stream",
                data: b"SWLAP",
            },
        ]);
        let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
        let text = String::from_utf8(body).unwrap();
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
        assert!(text.contains("name=\"meta\"\r\nContent-Type: application/json\r\n\r\n{}\r\n"));
        assert!(text.contains("name=\"lap\"; filename=\"a_b.swlap\""));
    }

    #[test]
    fn sends_a_token_over_https_or_loopback_only() {
        assert!(bearer_allowed("https://launcher.swofty.net"));
        assert!(bearer_allowed("http://127.0.0.1:8471"));
        assert!(bearer_allowed("http://localhost:1"));
        assert!(!bearer_allowed("http://10.0.0.5:8471"));
        assert!(!bearer_allowed("http://127.0.0.1.example.com"));
    }
}

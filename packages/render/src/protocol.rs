//! The launcher and the render process talk over the process's stdin and stdout. Stdin carries JSON lines: one
//! `start`, then a `beat` every 2 s; the process ends itself when they stop. Stdout carries one JSON line per
//! event, and a `frame` line is followed by exactly `len` bytes of JPEG.

use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read};
use std::path::PathBuf;

use crate::pack::MAX_FRAME;

/// The longest event line read.
pub const MAX_LINE: u64 = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    /// The add-on's folder, symlinks resolved: the root of what the page may load.
    pub root: PathBuf,
    /// The page, relative to `root`.
    pub page: String,
    pub input: serde_json::Value,
    /// The first frame to render.
    pub start: u32,
    /// The service's process id (`swofty run`); the render process ends when it does.
    pub parent: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToHost {
    Start(Start),
    Beat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum FromHost {
    /// The page's `prepare` answered.
    Prepared { frames: u32 },
    /// Frame `i`, followed by `len` bytes.
    Frame { i: u32, len: u32 },
    /// The page failed: the job fails.
    Error { text: String },
    /// Every frame was sent.
    Done,
    /// The webview's process died: the job is tried again.
    Crashed { why: String },
    /// This PC can't render (no WebView2 runtime, WebKitGTK failed): every job is `unavailable`.
    Unavailable { why: String },
}

impl ToHost {
    pub fn line(&self) -> String {
        let mut text = serde_json::to_string(self).unwrap_or_default();
        text.push('\n');
        text
    }

    pub fn parse(line: &str) -> Option<Self> {
        serde_json::from_str(line.trim()).ok()
    }
}

impl FromHost {
    pub fn line(&self) -> String {
        let mut text = serde_json::to_string(self).unwrap_or_default();
        text.push('\n');
        text
    }
}

/// Reads the next event and, for a frame, its bytes. `None` at the end of the stream.
pub fn read(reader: &mut impl BufRead) -> io::Result<Option<(FromHost, Vec<u8>)>> {
    let mut line = Vec::new();
    reader.by_ref().take(MAX_LINE).read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "an event line is cut off or too long",
        ));
    }
    let event: FromHost =
        serde_json::from_slice(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut payload = Vec::new();
    if let FromHost::Frame { len, .. } = &event {
        let len = *len as usize;
        if len > MAX_FRAME {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a frame over 2 MiB"));
        }
        payload.resize(len, 0);
        reader.read_exact(&mut payload)?;
    }
    Ok(Some((event, payload)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_round_trip_as_lines() {
        let start = ToHost::Start(Start {
            root: PathBuf::from("/data/addons/x"),
            page: "web/index.html".into(),
            input: serde_json::json!({"drivers": ["NOR", "PIA"]}),
            start: 120,
            parent: 77,
        });
        let line = start.line();
        assert!(line.ends_with('\n') && !line[..line.len() - 1].contains('\n'));
        assert!(line.starts_with(r#"{"op":"start","#));
        assert_eq!(ToHost::parse(&line), Some(start));
        assert_eq!(ToHost::parse(&ToHost::Beat.line()), Some(ToHost::Beat));
        assert_eq!(ToHost::Beat.line(), "{\"op\":\"beat\"}\n");
        assert_eq!(ToHost::parse("{\"op\":\"open\"}"), None);
    }

    #[test]
    fn events_and_frame_bytes_read_back() {
        let mut stream = Vec::new();
        stream.extend(FromHost::Prepared { frames: 2 }.line().bytes());
        stream.extend(FromHost::Frame { i: 0, len: 3 }.line().bytes());
        stream.extend_from_slice(b"a\nb");
        stream.extend(
            FromHost::Error {
                text: "boom\nline".into(),
            }
            .line()
            .bytes(),
        );
        stream.extend(FromHost::Done.line().bytes());
        let mut reader = io::Cursor::new(stream);
        assert_eq!(
            read(&mut reader).unwrap(),
            Some((FromHost::Prepared { frames: 2 }, vec![]))
        );
        assert_eq!(
            read(&mut reader).unwrap(),
            Some((FromHost::Frame { i: 0, len: 3 }, b"a\nb".to_vec()))
        );
        assert_eq!(
            read(&mut reader).unwrap(),
            Some((
                FromHost::Error {
                    text: "boom\nline".into()
                },
                vec![]
            ))
        );
        assert_eq!(read(&mut reader).unwrap(), Some((FromHost::Done, vec![])));
        assert_eq!(read(&mut reader).unwrap(), None);
    }

    #[test]
    fn a_bad_stream_is_an_error() {
        let oversize = FromHost::Frame {
            i: 0,
            len: MAX_FRAME as u32 + 1,
        }
        .line();
        assert!(read(&mut io::Cursor::new(oversize)).is_err());
        let short = [FromHost::Frame { i: 0, len: 10 }.line().as_bytes(), &b"abc"[..]].concat();
        assert!(read(&mut io::Cursor::new(short)).is_err());
        assert!(read(&mut io::Cursor::new(b"not json\n".to_vec())).is_err());
        assert!(read(&mut io::Cursor::new(b"{\"ev\":\"done\"}".to_vec())).is_err());
        let long = vec![b'x'; MAX_LINE as usize + 10];
        assert!(read(&mut io::Cursor::new(long)).is_err());
    }
}

use crate::bytes::Reader;
use crate::{Error, Result};

pub(crate) fn i32(r: &mut Reader) -> Result<i32> {
    Ok(r.u32()? as i32)
}

pub(crate) fn i64(r: &mut Reader) -> Result<i64> {
    Ok(r.u64()? as i64)
}

pub(crate) fn bool32(r: &mut Reader) -> Result<bool> {
    Ok(r.u32()? != 0)
}

pub(crate) fn count(r: &mut Reader, size: usize) -> Result<usize> {
    let at = r.pos;
    let n = i32(r)?;
    let left = r.data.len() - r.pos;
    if n < 0 || n as usize > left / size.max(1) {
        return Err(Error::Format(format!(
            "array count {n} at {at:#x} is out of range"
        )));
    }
    Ok(n as usize)
}

/// An `FString`: a signed length that counts the terminating NUL, Latin-1 bytes when positive and UTF-16 code
/// units when negative.
pub(crate) fn string(r: &mut Reader) -> Result<String> {
    let at = r.pos;
    let n = i32(r)?;
    let s = match n {
        0 => String::new(),
        n if n > 0 => {
            let bytes = r.take(n as usize)?;
            bytes.iter().map(|&b| b as char).collect()
        }
        n => {
            let units = n.unsigned_abs() as usize;
            let bytes = r
                .take(units.checked_mul(2).ok_or(Error::Eof(at))?)
                .map_err(|_| Error::Format(format!("string length {n} at {at:#x} is out of range")))?;
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
    };
    Ok(s.strip_suffix('\0').map(str::to_owned).unwrap_or(s))
}

pub(crate) fn put_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

pub(crate) fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_i32(out: &mut Vec<u8>, v: i32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_len(out: &mut Vec<u8>, n: usize) -> Result<()> {
    let n = i32::try_from(n).map_err(|_| Error::Format(format!("{n} items do not fit an array count")))?;
    put_i32(out, n);
    Ok(())
}

pub(crate) fn put_string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    if s.is_empty() {
        put_i32(out, 0);
    } else if s.is_ascii() {
        put_len(out, s.len() + 1)?;
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    } else {
        let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
        let n = i32::try_from(units.len())
            .map_err(|_| Error::Format("a string is too long for an FString".into()))?;
        put_i32(out, -n);
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_round_trip() {
        for s in [
            "",
            "../../../",
            "F1Manager24/Content/a.js",
            "Grand Prix de Montréal",
            "日本",
        ] {
            let mut out = Vec::new();
            put_string(&mut out, s).unwrap();
            let mut r = Reader::new(&out, 0);
            assert_eq!(string(&mut r).unwrap(), s);
            assert_eq!(r.pos, out.len());
        }
        let mut out = Vec::new();
        put_string(&mut out, "é").unwrap();
        assert_eq!(&out[..4], &(-2i32).to_le_bytes());
    }

    #[test]
    fn rejects_bad_lengths() {
        let mut out = Vec::new();
        put_i32(&mut out, 100);
        out.extend_from_slice(b"short");
        assert!(string(&mut Reader::new(&out, 0)).is_err());
        let mut out = Vec::new();
        put_i32(&mut out, i32::MIN);
        assert!(string(&mut Reader::new(&out, 0)).is_err());
        let mut out = Vec::new();
        put_i32(&mut out, 1_000_000);
        assert!(count(&mut Reader::new(&out, 0), 4).is_err());
    }
}

//! Unreal Engine SaveGame files (`GVAS`): the header and the tagged properties after it, read and written back
//! byte for byte. F1 Manager 2024 writes them with UE 5.1: save game version 3, package versions 522 and 1008,
//! property tags before UE 5.4's complete type names.

use crate::{Error, Result};

const MAGIC: &[u8; 4] = b"GVAS";
const NONE: &str = "None";

/// Struct types Unreal writes as their own binary layout, never as tagged properties.
const NATIVE_STRUCTS: &[&str] = &[
    "DateTime",
    "Timespan",
    "Guid",
    "Vector",
    "Vector2D",
    "Vector4",
    "Rotator",
    "Quat",
    "LinearColor",
    "Color",
    "IntPoint",
    "IntVector",
    "Box",
    "Box2D",
    "SoftObjectPath",
    "SoftClassPath",
];

/// The part of a SaveGame file before its properties, kept as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    raw: Vec<u8>,
    pub save_version: i32,
    pub engine: String,
    pub branch: String,
    pub class: String,
}

/// A SaveGame file's header and properties, and the bytes after the properties' end.
#[derive(Debug, Clone, PartialEq)]
pub struct Gvas {
    pub header: Header,
    pub props: Vec<Property>,
}

/// One tagged property.
#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub name: String,
    pub kind: String,
    pub index: i32,
    /// The tag after the array index: the type's own fields and the optional property GUID.
    tag: Vec<u8>,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(Text),
    Int8(i8),
    Int(i32),
    Int64(i64),
    /// A struct written as tagged properties.
    Struct(Vec<Property>),
    /// Any other value, as its bytes.
    Raw(Vec<u8>),
}

/// An `FString`, with the encoding it was read in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    wide: bool,
}

impl Text {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let wide = !text.is_ascii();
        Self { text, wide }
    }
}

impl Gvas {
    /// Reads the header and the properties from the start of `bytes`; gives the offset where the properties end.
    pub fn parse(bytes: &[u8]) -> Result<(Gvas, usize)> {
        let mut r = Reader { bytes, at: 0 };
        let header = header(&mut r)?;
        let props = properties(&mut r)?;
        Ok((Gvas { header, props }, r.at))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.raw.clone();
        write_properties(&mut out, &self.props);
        out
    }

    pub fn get(&self, name: &str, index: i32) -> Option<&Property> {
        self.props.iter().find(|p| p.name == name && p.index == index)
    }

    pub fn get_mut(&mut self, name: &str, index: i32) -> Option<&mut Property> {
        self.props.iter_mut().find(|p| p.name == name && p.index == index)
    }
}

impl Property {
    /// A new property of `kind` holding `value`, with no property GUID: a string, or an integer that fits the
    /// integer kind. None for a kind whose tag holds type data.
    pub fn new(name: &str, kind: &str, value: Value) -> Option<Self> {
        let value = match (kind, value) {
            ("StrProperty", Value::Str(t)) => Value::Str(t),
            ("ByteProperty", _) => return None,
            (_, v) => self::value(kind, None, &int_bytes(kind, v.int()?)?),
        };
        Some(Self {
            name: name.into(),
            kind: kind.into(),
            index: 0,
            tag: vec![0],
            value,
        })
    }

    pub fn field(&self, name: &str) -> Option<&Value> {
        self.field_property(name).map(|p| &p.value)
    }

    pub fn field_property(&self, name: &str) -> Option<&Property> {
        match &self.value {
            Value::Struct(props) => props.iter().find(|p| p.name == name),
            _ => None,
        }
    }

    /// The value of an integer property of any integer kind.
    pub fn int(&self) -> Option<i64> {
        match &self.value {
            Value::Raw(raw) => int_of(&self.kind, raw),
            v => v.int(),
        }
    }

    /// The value of a boolean property, which Unreal keeps in the tag.
    pub fn flag(&self) -> Option<bool> {
        match self.kind.as_str() {
            "BoolProperty" => self.tag.first().map(|b| *b != 0),
            _ => None,
        }
    }

    /// Replaces the value of the struct field `name` when it has one of the same kind.
    pub fn set_field(&mut self, name: &str, value: Value) -> bool {
        let Value::Struct(props) = &mut self.value else {
            return false;
        };
        match props.iter_mut().find(|p| p.name == name) {
            Some(p) if std::mem::discriminant(&p.value) == std::mem::discriminant(&value) => {
                p.value = value;
                true
            }
            _ => false,
        }
    }

    /// Puts `value` in the struct field `name`. A field the struct has keeps its kind: an integer of another
    /// integer kind is written in the field's kind when it fits. Unreal leaves out every field that holds its
    /// default, so a field the struct leaves out is added as the kind `fields` declares for it, after the fields
    /// `fields` declares before it, unless `value` is that default. `fields` lists the struct's fields in the order
    /// it declares them; a name it doesn't list is never added.
    pub fn put_field(&mut self, name: &str, value: Value, fields: &[(&str, &str)]) -> bool {
        let Value::Struct(props) = &mut self.value else {
            return false;
        };
        if let Some(p) = props.iter_mut().find(|p| p.name == name) {
            return p.put(value);
        }
        let Some(declared) = fields.iter().position(|(n, _)| *n == name) else {
            return false;
        };
        let Some(added) = Property::new(name, fields[declared].1, value) else {
            return false;
        };
        if added.is_default() {
            return true;
        }
        let before = &fields[..declared];
        let at = props
            .iter()
            .rposition(|p| before.iter().any(|(n, _)| *n == p.name))
            .map_or(0, |i| i + 1);
        props.insert(at, added);
        true
    }

    fn put(&mut self, to: Value) -> bool {
        if std::mem::discriminant(&self.value) == std::mem::discriminant(&to) {
            self.value = to;
            return true;
        }
        let bytes = self.int().and(to.int()).and_then(|v| int_bytes(&self.kind, v));
        match bytes {
            Some(bytes) => {
                self.value = value(&self.kind, None, &bytes);
                true
            }
            None => false,
        }
    }

    fn is_default(&self) -> bool {
        match &self.value {
            Value::Str(t) => t.text.is_empty(),
            _ => self.int() == Some(0),
        }
    }
}

/// The value of an integer property of `kind` from its bytes.
fn int_of(kind: &str, raw: &[u8]) -> Option<i64> {
    Some(match kind {
        "Int8Property" => i8::from_le_bytes(raw.try_into().ok()?).into(),
        "ByteProperty" => u8::from_le_bytes(raw.try_into().ok()?).into(),
        "Int16Property" => i16::from_le_bytes(raw.try_into().ok()?).into(),
        "UInt16Property" => u16::from_le_bytes(raw.try_into().ok()?).into(),
        "IntProperty" => i32::from_le_bytes(raw.try_into().ok()?).into(),
        "UInt32Property" => u32::from_le_bytes(raw.try_into().ok()?).into(),
        "Int64Property" => i64::from_le_bytes(raw.try_into().ok()?),
        "UInt64Property" => i64::try_from(u64::from_le_bytes(raw.try_into().ok()?)).ok()?,
        _ => return None,
    })
}

/// The bytes of `v` as an integer property of `kind`, when it fits.
fn int_bytes(kind: &str, v: i64) -> Option<Vec<u8>> {
    Some(match kind {
        "Int8Property" => i8::try_from(v).ok()?.to_le_bytes().to_vec(),
        "ByteProperty" => u8::try_from(v).ok()?.to_le_bytes().to_vec(),
        "Int16Property" => i16::try_from(v).ok()?.to_le_bytes().to_vec(),
        "UInt16Property" => u16::try_from(v).ok()?.to_le_bytes().to_vec(),
        "IntProperty" => i32::try_from(v).ok()?.to_le_bytes().to_vec(),
        "UInt32Property" => u32::try_from(v).ok()?.to_le_bytes().to_vec(),
        "Int64Property" => v.to_le_bytes().to_vec(),
        "UInt64Property" => u64::try_from(v).ok()?.to_le_bytes().to_vec(),
        _ => return None,
    })
}

impl Value {
    pub fn str(&self) -> Option<&str> {
        match self {
            Value::Str(t) => Some(&t.text),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i64> {
        match *self {
            Value::Int8(v) => Some(v.into()),
            Value::Int(v) => Some(v.into()),
            Value::Int64(v) => Some(v),
            _ => None,
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| Error::Other(format!("save file ends inside a value at byte {}", self.at)))?;
        let out = &self.bytes[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("taken length"))
    }

    fn i32(&mut self) -> Result<i32> {
        self.array().map(i32::from_le_bytes)
    }

    fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u8(&mut self) -> Result<u8> {
        self.array::<1>().map(|b| b[0])
    }

    fn text(&mut self) -> Result<Text> {
        let at = self.at;
        let len = self.i32()?;
        let bad = || Error::Other(format!("save file has a broken string at byte {at}"));
        match len {
            0 => Ok(Text {
                text: String::new(),
                wide: false,
            }),
            n if n > 0 => {
                let raw = self.take(n as usize)?;
                let (body, nul) = raw.split_at(raw.len() - 1);
                if nul != [0] {
                    return Err(bad());
                }
                Ok(Text {
                    text: body.iter().map(|&b| char::from(b)).collect(),
                    wide: false,
                })
            }
            n => {
                let units = n.checked_neg().ok_or_else(bad)? as usize;
                let raw = self.take(units.checked_mul(2).ok_or_else(bad)?)?;
                let mut wide: Vec<u16> = raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                if wide.pop() != Some(0) {
                    return Err(bad());
                }
                Ok(Text {
                    text: String::from_utf16(&wide).map_err(|_| bad())?,
                    wide: true,
                })
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        self.text().map(|t| t.text)
    }
}

fn header(r: &mut Reader<'_>) -> Result<Header> {
    if r.take(4).ok() != Some(MAGIC.as_slice()) {
        return Err(Error::Other("not an Unreal save file (no GVAS header)".into()));
    }
    let save_version = r.i32()?;
    r.i32()?;
    if save_version >= 3 {
        r.i32()?;
    }
    let (major, minor, patch) = (r.u16()?, r.u16()?, r.u16()?);
    let build = r.i32()? as u32 & 0x7fff_ffff;
    let branch = r.string()?;
    r.i32()?;
    let versions = r.i32()?;
    if !(0..=4096).contains(&versions) {
        return Err(Error::Other(format!(
            "save file lists {versions} custom versions"
        )));
    }
    r.take(versions as usize * 20)?;
    let class = r.string()?;
    Ok(Header {
        raw: r.bytes[..r.at].to_vec(),
        save_version,
        engine: format!("{major}.{minor}.{patch}-{build}"),
        branch,
        class,
    })
}

fn properties(r: &mut Reader<'_>) -> Result<Vec<Property>> {
    let mut out = Vec::new();
    loop {
        let name = r.string()?;
        if name == NONE {
            return Ok(out);
        }
        out.push(property(r, name)?);
    }
}

fn property(r: &mut Reader<'_>, name: String) -> Result<Property> {
    let kind = r.string()?;
    let size = r.i32()?;
    let index = r.i32()?;
    let tag_at = r.at;
    let mut struct_name = None;
    match kind.as_str() {
        "StructProperty" => {
            struct_name = Some(r.string()?);
            r.take(16)?;
        }
        "BoolProperty" => {
            r.u8()?;
        }
        "ByteProperty" | "EnumProperty" | "ArrayProperty" | "SetProperty" => {
            r.string()?;
        }
        "MapProperty" => {
            r.string()?;
            r.string()?;
        }
        _ => {}
    }
    if r.u8()? != 0 {
        r.take(16)?;
    }
    let tag = r.bytes[tag_at..r.at].to_vec();
    let size = usize::try_from(size)
        .map_err(|_| Error::Other(format!("save property {name} has a negative size")))?;
    let raw = r.take(size)?;
    let value = value(&kind, struct_name.as_deref(), raw);
    Ok(Property {
        name,
        kind,
        index,
        tag,
        value,
    })
}

/// The value of a property of type `kind`, or its bytes when reading it another way wouldn't write it back the same.
fn value(kind: &str, struct_name: Option<&str>, raw: &[u8]) -> Value {
    let parsed = match (kind, raw.len()) {
        ("Int8Property", 1) => Some(Value::Int8(raw[0] as i8)),
        ("IntProperty", 4) => Some(Value::Int(i32::from_le_bytes(raw.try_into().expect("4 bytes")))),
        ("Int64Property", 8) => Some(Value::Int64(i64::from_le_bytes(raw.try_into().expect("8 bytes")))),
        ("StrProperty", _) => {
            let mut r = Reader { bytes: raw, at: 0 };
            r.text().ok().filter(|_| r.at == raw.len()).map(Value::Str)
        }
        ("StructProperty", _) if !struct_name.is_some_and(|s| NATIVE_STRUCTS.contains(&s)) => {
            let mut r = Reader { bytes: raw, at: 0 };
            properties(&mut r)
                .ok()
                .filter(|_| r.at == raw.len())
                .map(Value::Struct)
        }
        _ => None,
    };
    match parsed {
        Some(v) if encode(&v) == raw => v,
        _ => Value::Raw(raw.to_vec()),
    }
}

fn write_text(out: &mut Vec<u8>, t: &Text) {
    if t.text.is_empty() {
        out.extend_from_slice(&0i32.to_le_bytes());
    } else if t.wide || t.text.chars().any(|c| u32::from(c) > 0xff) {
        let units: Vec<u16> = t.text.encode_utf16().chain([0]).collect();
        out.extend_from_slice(&(-(units.len() as i32)).to_le_bytes());
        units.iter().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
    } else {
        out.extend_from_slice(&(t.text.chars().count() as i32 + 1).to_le_bytes());
        out.extend(t.text.chars().map(|c| u32::from(c) as u8));
        out.push(0);
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_text(
        out,
        &Text {
            text: s.to_owned(),
            wide: false,
        },
    );
}

fn encode(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    match value {
        Value::Str(t) => write_text(&mut out, t),
        Value::Int8(v) => out.push(*v as u8),
        Value::Int(v) => out.extend_from_slice(&v.to_le_bytes()),
        Value::Int64(v) => out.extend_from_slice(&v.to_le_bytes()),
        Value::Struct(props) => write_properties(&mut out, props),
        Value::Raw(b) => out.extend_from_slice(b),
    }
    out
}

fn write_properties(out: &mut Vec<u8>, props: &[Property]) {
    for p in props {
        let value = encode(&p.value);
        write_str(out, &p.name);
        write_str(out, &p.kind);
        out.extend_from_slice(&(value.len() as i32).to_le_bytes());
        out.extend_from_slice(&p.index.to_le_bytes());
        out.extend_from_slice(&p.tag);
        out.extend_from_slice(&value);
    }
    write_str(out, NONE);
}

#[cfg(test)]
pub(crate) mod build {
    //! SaveGame bytes for tests.

    use super::*;

    pub fn save_header(class: &str) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for v in [3i32, 522, 1008] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [5u16, 1, 1] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&0x8007_9bd3u32.to_le_bytes());
        write_str(&mut out, "++volta24+game+1.11.0");
        out.extend_from_slice(&3i32.to_le_bytes());
        out.extend_from_slice(&1i32.to_le_bytes());
        out.extend_from_slice(&[7; 16]);
        out.extend_from_slice(&2i32.to_le_bytes());
        write_str(&mut out, class);
        out
    }

    pub fn prop(name: &str, value: Value) -> Property {
        let kind = match &value {
            Value::Str(_) => "StrProperty",
            Value::Int8(_) => "Int8Property",
            Value::Int(_) => "IntProperty",
            Value::Int64(_) => "Int64Property",
            Value::Struct(_) => "StructProperty",
            Value::Raw(_) => "UInt32Property",
        };
        prop_at(name, 0, kind, value)
    }

    pub fn prop_at(name: &str, index: i32, kind: &str, value: Value) -> Property {
        let mut tag = Vec::new();
        if kind == "StructProperty" {
            write_str(&mut tag, "CareerSaveMetaData");
            tag.extend_from_slice(&[0; 16]);
        }
        tag.push(0);
        Property {
            name: name.into(),
            kind: kind.into(),
            index,
            tag,
            value,
        }
    }

    pub fn flag(name: &str, on: bool) -> Property {
        Property {
            name: name.into(),
            kind: "BoolProperty".into(),
            index: 0,
            tag: vec![u8::from(on), 0],
            value: Value::Raw(Vec::new()),
        }
    }

    pub fn file(class: &str, props: &[Property]) -> Vec<u8> {
        let mut out = save_header(class);
        write_properties(&mut out, props);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;

    #[test]
    fn reads_and_writes_back_a_header_and_nested_properties() {
        let meta = Value::Struct(vec![
            prop("Checksum", Value::Str(Text::new("00ff"))),
            prop("Day", Value::Int64(45737)),
            prop("TeamID", Value::Int8(2)),
            prop("LastName", Value::Str(Text::new("Pérez"))),
            prop("Wide", Value::Str(Text::new("Hülkenberg 日本"))),
            prop("Empty", Value::Str(Text::new(""))),
        ]);
        let mut bytes = file(
            "/Script/RaceGame.CareerSaveGame",
            &[
                prop("MetaData", meta.clone()),
                prop_at("m_metadataBackup", 1, "StructProperty", meta),
                prop("SaveVersion", Value::Raw(vec![4, 0, 0, 0])),
            ],
        );
        bytes.extend_from_slice(&[0, 0, 0, 0, 9, 9]);
        let (gvas, end) = Gvas::parse(&bytes).unwrap();
        assert_eq!(gvas.header.class, "/Script/RaceGame.CareerSaveGame");
        assert_eq!(gvas.header.engine, "5.1.1-498643");
        assert_eq!(gvas.header.branch, "++volta24+game+1.11.0");
        assert_eq!(end, bytes.len() - 6);
        assert_eq!(gvas.to_bytes(), bytes[..end]);
        let m = gvas.get("MetaData", 0).unwrap();
        assert_eq!(m.field("Day").and_then(Value::int), Some(45737));
        assert_eq!(m.field("LastName").and_then(Value::str), Some("Pérez"));
        assert_eq!(m.field("Wide").and_then(Value::str), Some("Hülkenberg 日本"));
        assert!(gvas.get("m_metadataBackup", 1).is_some());
        assert!(gvas.get("m_metadataBackup", 0).is_none());
    }

    #[test]
    fn a_changed_string_moves_the_sizes_around_it() {
        let meta = Value::Struct(vec![
            prop("FirstName", Value::Str(Text::new("Lewis"))),
            prop("TeamID", Value::Int8(1)),
        ]);
        let bytes = file("/Script/RaceGame.CareerSaveGame", &[prop("MetaData", meta)]);
        let (mut gvas, _) = Gvas::parse(&bytes).unwrap();
        let m = gvas.get_mut("MetaData", 0).unwrap();
        assert!(m.set_field("FirstName", Value::Str(Text::new("Kimi Antonelli"))));
        assert!(!m.set_field("FirstName", Value::Int8(3)));
        assert!(!m.set_field("Missing", Value::Int8(3)));
        let again = gvas.to_bytes();
        assert_eq!(again.len(), bytes.len() + 9);
        let (read, end) = Gvas::parse(&again).unwrap();
        assert_eq!(end, again.len());
        let m = read.get("MetaData", 0).unwrap();
        assert_eq!(m.field("FirstName").and_then(Value::str), Some("Kimi Antonelli"));
        assert_eq!(m.field("TeamID").and_then(Value::int), Some(1));
    }

    #[test]
    fn keeps_values_it_cannot_write_back_the_same_as_bytes() {
        let mut odd = Vec::new();
        odd.extend_from_slice(&1i32.to_le_bytes());
        odd.push(0);
        let bytes = file(
            "/Script/RaceGame.CareerSaveGame",
            &[prop_at("Name", 0, "StrProperty", Value::Raw(odd.clone()))],
        );
        let (gvas, _) = Gvas::parse(&bytes).unwrap();
        assert_eq!(gvas.props[0].value, Value::Raw(odd));
        assert_eq!(gvas.to_bytes(), bytes);
    }

    #[test]
    fn refuses_files_that_are_not_save_games() {
        assert!(Gvas::parse(b"SQLite format 3\0").is_err());
        let mut bytes = save_header("/Script/RaceGame.CareerSaveGame");
        write_str(&mut bytes, "MetaData");
        write_str(&mut bytes, "StrProperty");
        bytes.extend_from_slice(&1000i32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.push(0);
        assert!(Gvas::parse(&bytes).is_err());
    }
}

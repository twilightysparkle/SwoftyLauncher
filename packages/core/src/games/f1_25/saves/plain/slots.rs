//! The slots of a slot container, read from its bytes as the core records them in a plain generation.

use super::{Container, Plain, Slot};
use crate::saves::bag::{Bag, Value as BagValue};

/// The flags of a slot the stock continue screens leave out.
pub(crate) const HIDDEN: u32 = 0x41;

pub(crate) fn bag_at<'a>(b: &'a Bag, key: &str) -> Option<&'a Bag> {
    match b.get(key)? {
        BagValue::Bag(inner) => Some(inner),
        _ => None,
    }
}

pub(crate) fn text_of(b: &Bag, key: &str) -> Option<String> {
    text_in(b.get(key)?)
}

pub(crate) fn text_in(v: &BagValue) -> Option<String> {
    let s = match v {
        BagValue::S128(t) | BagValue::S256(t) | BagValue::St64(t) | BagValue::St32(t) | BagValue::Sstr(t) => {
            t.as_str()?.trim().to_owned()
        }
        _ => return None,
    };
    (!s.is_empty()).then_some(s)
}

pub(crate) fn unsigned_of(b: &Bag, key: &str) -> Option<u64> {
    match b.get(key)? {
        BagValue::U8(v) => Some(u64::from(*v)),
        BagValue::U16(v) => Some(u64::from(*v)),
        BagValue::U32(v) => Some(u64::from(*v)),
        BagValue::U64(v) => Some(*v),
        _ => None,
    }
}

pub(crate) fn small_of(b: &Bag, key: &str) -> Option<u32> {
    match b.get(key)? {
        BagValue::I32(v) => u32::try_from(*v).ok(),
        _ => unsigned_of(b, key).and_then(|v| u32::try_from(v).ok()),
    }
}

/// A slot of a save file's `<mode>_SaveSlotGameModeComponent` with the fields the core records for it in a plain
/// generation.
fn slot_of(b: &Bag) -> Option<Slot> {
    Some(Slot {
        slot: small_of(b, "slot_id")?,
        guid: format!("0x{:016x}", unsigned_of(b, "slot_guid")?),
        name: text_of(b, "name").unwrap_or_default(),
        season: small_of(b, "info_season"),
        round: small_of(b, "info_weekend"),
        team: small_of(b, "info_team"),
        driver: small_of(b, "info_driver"),
        last_played: unsigned_of(b, "info_date")
            .and_then(|v| i64::try_from(v).ok())
            .unwrap_or(0),
        flags: small_of(b, "type_flag").unwrap_or(0),
    })
}

pub(crate) fn slots_of(component: &Bag) -> Vec<Slot> {
    let Some(BagValue::List(list)) = bag_at(component, "data").and_then(|d| d.get("slots")) else {
        return Vec::new();
    };
    list.items
        .iter()
        .filter_map(|v| match v {
            BagValue::Bag(b) => slot_of(b),
            _ => None,
        })
        .collect()
}

impl Plain {
    /// The slots of a slot container the game did not register (its addon's mode is not in the build), read from the
    /// container the plain store kept: the manifest lists none for it.
    pub(crate) fn kept_slots(&self, generation: u64, c: &Container) -> Vec<Slot> {
        std::fs::read(self.bag_path(generation, c))
            .ok()
            .and_then(|b| crate::saves::bag::decode(&b).ok())
            .map(|bag| slots_of(&bag))
            .unwrap_or_default()
    }
}

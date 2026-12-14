//! How the in-game core loads: every Gameface view loads `js/config/RequireConfig.js` first, and the game's own is
//! a one-line RequireJS config, so the generated pak carries the core's own copy (`hook/RequireConfig.js` in the
//! core folder), which maps `swofty/` and requires `swofty/core`. Nothing of the game's is read or shipped; only the
//! stock entry's size in the pak index is checked, to warn when the game's file is no longer the one-liner ours
//! replaces.

use super::stock::Stock;
use super::ui::UI_ROOT;

/// The core's copy, in the core folder.
pub const SOURCE: &str = "hook/RequireConfig.js";
/// Where it goes below `/Game/UIGameface/`.
pub const TARGET: &str = "js/config/RequireConfig.js";
/// The size of the game's own file in build 17356935: `var require = { baseUrl: 'js/', paths: {} };` and its
/// source map line.
pub const STOCK_SIZE: u64 = 98;

/// A warning when the game's own `RequireConfig.js` isn't the file ours replaces, or can't be checked.
pub fn check(stock: &dyn Stock) -> Option<String> {
    match stock.size(&format!("{UI_ROOT}/{TARGET}")) {
        Ok(STOCK_SIZE) => None,
        Ok(size) => Some(format!(
            "the game's {TARGET} is {size} bytes, not the {STOCK_SIZE} of the one-line config the core's replaces; the game may have changed it"
        )),
        Err(e) => Some(format!("the game's {TARGET} can't be checked: {e}")),
    }
}

use std::ffi::{c_char, c_int, c_void};

pub const SETTING_TOGGLE: u32 = 1;
pub const SETTING_SLIDER: u32 = 2;
pub const SETTING_CHOICE: u32 = 3;

pub const SETTING_GRAPHS_VERSION: u32 = 1;
pub const SETTING_GRAPH_POINTS: usize = 65;
pub type SwoftyCoreSettingGraphsFn = unsafe extern "C" fn(version: u32) -> *const SwoftySettingGraphs;

/// Initialise size before polling. A ticket is valid for one publication on the focused row.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftySettingGraphRequest {
    pub size: u32,
    pub milliseconds: u32,
    pub ticket: u64,
    pub id: [c_char; 41],
}

/// Separate from the version 9 SwoftyApi table. The core copies samples during publish.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftySettingGraphs {
    pub size: u32,
    pub version: u32,
    pub request: Option<unsafe extern "C" fn(out: *mut SwoftySettingGraphRequest) -> c_int>,
    pub publish:
        Option<unsafe extern "C" fn(ticket: u64, span: u32, samples: *const f32, count: u32) -> c_int>,
}

pub type SettingFn =
    unsafe extern "C" fn(id: *const c_char, kind: u32, out: *mut SwoftySettingValue) -> c_int;
pub type SettingChangedFn =
    unsafe extern "C" fn(id: *const c_char, value: *const SwoftySettingValue, user: *mut c_void);
pub type WatchSettingFn =
    unsafe extern "C" fn(id: *const c_char, f: Option<SettingChangedFn>, user: *mut c_void) -> c_int;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwoftySettingValue {
    pub kind: u32,
    pub toggle: i32,
    pub slider: f64,
    pub choice: *const c_char,
}

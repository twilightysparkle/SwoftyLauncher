use std::ffi::{c_char, c_int};

pub const MFD_VERSION: u32 = 1;
pub const MFD_ROW_BYTES: usize = 33;
pub const MFD_ADDON_BYTES: usize = 64;
pub const MFD_TEXT_BYTES: usize = 17;
pub const MFD_LABEL_BYTES: usize = 25;
pub const MFD_OK: c_int = 0;
pub const MFD_NO_ROW: c_int = 1;
pub const MFD_BAD_VALUE: c_int = 2;
pub const MFD_OFF: c_int = 3;
pub const MFD_TONE_WHITE: u32 = 0;
pub const MFD_TONE_GREEN: u32 = 1;
pub const MFD_TONE_AMBER: u32 = 2;
pub const MFD_TONE_RED: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyMfd {
    pub size: u32,
    pub version: u32,
    pub value: Option<unsafe extern "C" fn(row: *const c_char, index: *mut u32) -> c_int>,
    pub set_value: Option<unsafe extern "C" fn(row: *const c_char, index: u32) -> c_int>,
    pub set_text: Option<unsafe extern "C" fn(row: *const c_char, text: *const c_char) -> c_int>,
    pub set_tone: Option<unsafe extern "C" fn(row: *const c_char, tone: u32) -> c_int>,
    pub set_pit_info:
        Option<unsafe extern "C" fn(label: *const c_char, value: *const c_char, tone: u32) -> c_int>,
}

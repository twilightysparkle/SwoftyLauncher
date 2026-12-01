use std::ffi::{c_char, c_int};

pub const RADIO_VERSION: u32 = 2;
pub const RADIO_TEXT_BYTES: usize = 240;
pub const RADIO_AUDIO_BYTES: usize = 120;
pub const RADIO_DRIVER_BYTES: usize = 64;
pub const RADIO_ADDON_BYTES: usize = 64;
pub const RADIO_NO_CAR: u8 = 0xff;
pub const RADIO_MIN_MS: u32 = 800;
pub const RADIO_MAX_MS: u32 = 30000;
pub const RADIO_RATE_LINES: u32 = 8;
pub const RADIO_RATE_WINDOW_MS: u32 = 10000;
pub const RADIO_QUEUE_LINES: u32 = 16;
pub const RADIO_WAIT_MS: u32 = 30000;
pub const RADIO_CLIPS: u32 = 24;
pub const RADIO_CROSSFADE_MS: u32 = 6;
pub const RADIO_GAIN_MAX: u32 = 4;
pub const RADIO_LIMIT_MILLIDB: i32 = -100;
pub const RADIO_TRANSCRIPT: u32 = 0x1;

pub const RADIO_ENGINEER: u8 = 0;
pub const RADIO_DRIVER: u8 = 1;

pub const RADIO_OTHER: u8 = 0;
pub const RADIO_STRATEGY: u8 = 1;
pub const RADIO_INCIDENT: u8 = 2;

pub const RADIO_OK: c_int = 0;
pub const RADIO_OFF: c_int = 1;
pub const RADIO_NO_ADDON: c_int = 2;
pub const RADIO_BAD_TEXT: c_int = 3;
pub const RADIO_TOO_LONG: c_int = 4;
pub const RADIO_BAD_AUDIO: c_int = 5;
pub const RADIO_BAD_SPEAKER: c_int = 6;
pub const RADIO_RATE_LIMITED: c_int = 7;
pub const RADIO_FULL: c_int = 8;
pub const RADIO_UNKNOWN: c_int = 9;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyRadioLine {
    pub size: u32,
    pub vehicle: u8,
    pub role: u8,
    pub category: u8,
    pub reserved: u8,
    pub duration_ms: u32,
    pub driver: *const c_char,
    pub text: *const c_char,
    pub audio: *const c_char,
    pub clips: *const *const c_char,
    pub clip_count: u32,
    pub gain: f32,
    pub flags: u32,
    pub reserved2: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyRadio {
    pub size: u32,
    pub version: u32,
    pub post: Option<unsafe extern "C" fn(line: *const SwoftyRadioLine, id: *mut u32) -> c_int>,
    pub cancel: Option<unsafe extern "C" fn(id: u32) -> c_int>,
    pub pending: Option<unsafe extern "C" fn() -> u32>,
}

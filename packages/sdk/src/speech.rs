use std::ffi::{c_char, c_int};

pub const SPEECH_VERSION: u32 = 1;
pub const SPEECH_NAME_BYTES: usize = 96;
pub const SPEECH_PARTS: u32 = 8;
pub const SPEECH_VALUES: u32 = 4;
pub const SPEECH_MUTES: u32 = 32;
pub const SPEECH_ANY_CATEGORY: u8 = 0xff;

pub const SPEECH_SECONDS: u32 = 1;
pub const SPEECH_LAPTIME: u32 = 2;
pub const SPEECH_NUMBER: u32 = 3;

pub const SPEECH_OK: c_int = 0;
pub const SPEECH_OFF: c_int = 1;
pub const SPEECH_NO_ADDON: c_int = 2;
pub const SPEECH_UNKNOWN: c_int = 3;
pub const SPEECH_BAD: c_int = 4;
pub const SPEECH_FULL: c_int = 5;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftySpeechValue {
    pub kind: u32,
    pub reserved: u32,
    pub value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftySpeech {
    pub size: u32,
    pub version: u32,
    pub mute: Option<unsafe extern "C" fn(speaker: *const c_char, category: u8) -> c_int>,
    pub unmute: Option<unsafe extern "C" fn(speaker: *const c_char, category: u8) -> c_int>,
    pub say_event: Option<
        unsafe extern "C" fn(
            event: *const c_char,
            values: *const SwoftySpeechValue,
            count: u32,
            id: *mut u32,
        ) -> c_int,
    >,
    pub say_stems:
        Option<unsafe extern "C" fn(stems: *const *const c_char, count: u32, id: *mut u32) -> c_int>,
    pub has_event: Option<unsafe extern "C" fn(event: *const c_char) -> c_int>,
    pub has_stem: Option<unsafe extern "C" fn(stem: *const c_char) -> c_int>,
    pub mute_event: Option<unsafe extern "C" fn(event: *const c_char) -> c_int>,
    pub unmute_event: Option<unsafe extern "C" fn(event: *const c_char) -> c_int>,
}

use std::ffi::{c_char, c_int, c_void};

pub const VOICE_VERSION: u32 = 1;
pub const VOICE_TEXT_BYTES: usize = 240;
pub const VOICE_PHRASE_BYTES: usize = 64;
pub const VOICE_ADDON_BYTES: usize = 64;
pub const VOICE_COMMANDS: u32 = 64;
pub const VOICE_ID_BIT: u32 = 0x8000_0000;

pub const VOICE_OK: c_int = 0;
pub const VOICE_OFF: c_int = 1;
pub const VOICE_NO_ADDON: c_int = 2;
pub const VOICE_TAKEN: c_int = 3;
pub const VOICE_LATE: c_int = 4;
pub const VOICE_NOT_RECOGNISER: c_int = 5;
pub const VOICE_BAD_TEXT: c_int = 6;
pub const VOICE_FULL: c_int = 7;
pub const VOICE_TOO_SMALL: c_int = 8;
pub const VOICE_NOT_ACTIVE: c_int = 9;

pub const VOICE_STATE_OFF: c_int = 0;
pub const VOICE_STATE_GAME: c_int = 1;
pub const VOICE_STATE_WAITING: c_int = 2;
pub const VOICE_STATE_IDLE: c_int = 3;
pub const VOICE_STATE_LISTENING: c_int = 4;

pub type SwoftyVoiceListenFn = unsafe extern "C" fn(user: *mut c_void, on: c_int);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyVoiceRecogniser {
    pub size: u32,
    pub reserved: u32,
    pub user: *mut c_void,
    pub listen: Option<SwoftyVoiceListenFn>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyVoice {
    pub size: u32,
    pub version: u32,
    pub recognise: Option<unsafe extern "C" fn(r: *const SwoftyVoiceRecogniser) -> c_int>,
    pub heard: Option<unsafe extern "C" fn(text: *const c_char, confidence: f32) -> c_int>,
    pub commands: Option<unsafe extern "C" fn(out: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub add: Option<unsafe extern "C" fn(phrase: *const c_char, id: *mut u32) -> c_int>,
    pub state: Option<unsafe extern "C" fn() -> c_int>,
    pub run: Option<unsafe extern "C" fn(command: *const c_char) -> c_int>,
}

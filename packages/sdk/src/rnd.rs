use std::ffi::{c_char, c_int};

use crate::SwoftyText;

pub const CAREER_RND_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyCareerRnd {
    pub size: u32,
    pub version: u32,
    pub teams: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub upgrades:
        Option<unsafe extern "C" fn(team: i64, json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub research: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub develop: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub fit: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub unfit: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub cancel: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub reset: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub last: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
}

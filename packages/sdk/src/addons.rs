use std::ffi::{c_char, c_int};

pub const ADDONS_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyAddons {
    pub size: u32,
    pub version: u32,
    pub on: Option<unsafe extern "C" fn(id: *const c_char) -> c_int>,
}

use std::ffi::{c_char, c_int, c_void};

pub const CAREER_WIZARD_CHOICES_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyCareerWizard {
    pub available: Option<unsafe extern "C" fn() -> c_int>,
    pub group: Option<unsafe extern "C" fn(out: *mut c_char, cap: usize) -> c_int>,
    pub starts_in_f1: Option<unsafe extern "C" fn(group: *const c_char, on: c_int) -> c_int>,
    pub tile_route:
        Option<unsafe extern "C" fn(group: *const c_char, from: *const c_char, to: *const c_char) -> c_int>,
    pub replace_step: Option<unsafe extern "C" fn(group: *const c_char, step: u32, with: u32) -> c_int>,
    pub force_option: Option<unsafe extern "C" fn(group: *const c_char, option: u32, with: u32) -> c_int>,
    pub confirm_route:
        Option<unsafe extern "C" fn(group: *const c_char, from: *const c_char, to: *const c_char) -> c_int>,
    pub hide_driver_tab:
        Option<unsafe extern "C" fn(group: *const c_char, tab: *const c_char, on: c_int) -> c_int>,
    pub clear: Option<unsafe extern "C" fn(group: *const c_char) -> c_int>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyWizardChoice {
    pub size: u32,
    pub step: u32,
    pub option: u32,
    pub next_step: u32,
    pub group: *const c_char,
    pub id: *const c_char,
    pub title: *const c_char,
    pub description: *const c_char,
    pub chosen: *const c_char,
    pub route: *const c_char,
    pub needs_option: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyCareerWizardChoices {
    pub version: u32,
    pub available: Option<unsafe extern "C" fn() -> c_int>,
    pub add: Option<unsafe extern "C" fn(choice: *const SwoftyWizardChoice) -> c_int>,
    pub remove: Option<unsafe extern "C" fn(group: *const c_char, id: *const c_char) -> c_int>,
    pub picked: Option<unsafe extern "C" fn(option: u32) -> c_int>,
    pub chosen_text: Option<unsafe extern "C" fn(option: u32, text: *const c_char) -> c_int>,
    pub step_route: Option<unsafe extern "C" fn(vm: *mut c_void) -> c_int>,
}

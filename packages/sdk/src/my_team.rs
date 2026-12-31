use std::ffi::{c_char, c_int};

use crate::SwoftyText;

pub const MY_TEAM_VERSION: u32 = 2;
pub const MY_TEAM_EXISTING: u32 = 1;
pub const MY_TEAM_COLOURS: u32 = 2;
pub const MY_TEAM_RELEASE_OLD: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyMyTeamInfo {
    pub size: u32,
    pub team_stat: u32,
    pub team_kind: u32,
    pub vehicle_stat: u32,
    pub vehicle_kind: u32,
    pub flags: u32,
    pub data_group: [c_char; 64],
    pub team_label: [c_char; 64],
    pub team_name: [c_char; 64],
    pub team_short_name: [c_char; 64],
    pub primary_colour: u32,
    pub secondary_colour: u32,
    pub menu_colour: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyMyTeam {
    pub version: u32,
    pub available: Option<unsafe extern "C" fn() -> c_int>,
    pub team: Option<unsafe extern "C" fn(out: *mut SwoftyMyTeamInfo) -> c_int>,
    pub grid_teams: Option<
        unsafe extern "C" fn(
            data_group: *const c_char,
            json: *mut c_char,
            cap: usize,
            len: *mut usize,
        ) -> c_int,
    >,
    pub adopt: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub adoption: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub clear_adoption: Option<unsafe extern "C" fn() -> c_int>,
    pub pick_team: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub hide_setup_tile: Option<unsafe extern "C" fn(tile: *const c_char, on: c_int) -> c_int>,
    pub cash: Option<unsafe extern "C" fn(balance: *mut i64) -> c_int>,
    pub add_cash: Option<unsafe extern "C" fn(amount: i64) -> c_int>,
    pub resource_points: Option<unsafe extern "C" fn(points: *mut i64) -> c_int>,
    pub add_resource_points: Option<unsafe extern "C" fn(amount: i64) -> c_int>,
    pub facilities: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub set_facility: Option<unsafe extern "C" fn(request_json: SwoftyText) -> c_int>,
    pub renown: Option<unsafe extern "C" fn(points: *mut f64, level: *mut i32) -> c_int>,
    pub add_renown: Option<unsafe extern "C" fn(delta: f64) -> c_int>,
    pub add_sponsor_loyalty: Option<unsafe extern "C" fn(amount: i32, reason: u32) -> c_int>,
    pub snapshot: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
    pub skip_setup_question: Option<unsafe extern "C" fn(question: *const c_char, on: c_int) -> c_int>,
    pub setup_text: Option<unsafe extern "C" fn(key: *const c_char, text: *const c_char) -> c_int>,
    pub switch_team: Option<
        unsafe extern "C" fn(
            to_team: u32,
            to_kind: u32,
            flags: u32,
            json: *mut c_char,
            cap: usize,
            len: *mut usize,
        ) -> c_int,
    >,
    pub offers: Option<unsafe extern "C" fn(request_json: SwoftyText, token: *mut u32) -> c_int>,
}

pub const MY_TEAM_GROUPS_VERSION: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SwoftyMyTeamGroups {
    pub size: u32,
    pub version: u32,
    pub groups: Option<unsafe extern "C" fn(json: *mut c_char, cap: usize, len: *mut usize) -> c_int>,
}

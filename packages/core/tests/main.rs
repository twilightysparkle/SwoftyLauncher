//! Every integration test of `swofty-core`, in one program: each program of its own would link the whole core again.
//! A new file in this folder needs its `mod` line here. `cargo test -p swofty-core --test main restore::` runs one file.

mod add_row_clone;
mod addon_storage;
mod boundary;
mod core_track_parity;
mod damaged_state;
mod derived_keys;
mod hud_build;
mod hud_motion;
mod hud_tower_rows;
mod hud_tower_template;
mod item_colours;
mod leaderboard_tabs;
mod native_plugins;
mod offline_stage;
mod profile_tracks;
mod real_erp_ops;
mod real_gvdb;
mod real_hud_yield;
mod real_lang;
mod real_maps;
mod real_menus;
mod real_merge_slices;
mod real_set_material;
mod real_track_flags;
mod real_ui_catalog;
mod real_ui_merge;
mod rename_stash;
mod restore;
mod session_recovery;
mod std16_launcher;
mod stock_check;
mod track_addons;
mod track_facts;
mod track_room_mark;

/// Cargo no longer finds the files by itself, so one without its line would never run.
#[test]
fn every_file_here_is_part_of_this_program() {
    let listed: Vec<&str> = include_str!("main.rs")
        .lines()
        .filter_map(|l| l.strip_prefix("mod ")?.strip_suffix(';'))
        .collect();
    let mut files: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests"))
        .unwrap()
        .filter_map(|f| Some(f.unwrap().file_name().to_str()?.strip_suffix(".rs")?.to_string()))
        .filter(|f| f != "main")
        .collect();
    files.sort();
    assert_eq!(listed, files);
}

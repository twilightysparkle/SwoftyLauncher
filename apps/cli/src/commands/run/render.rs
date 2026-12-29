//! The render service (`swofty_render`) runs while this process follows the game, so the videos add-ons ask for
//! render in launcher play and in test runs alike. It stops, killing any render, when the game exits.

use std::collections::HashMap;
use std::path::PathBuf;

use swofty_core::store::Store;
use swofty_render::service::{Options, Service};

use crate::console::output::say;

pub(super) fn start(store: &Store, profile: &str) -> Option<Service> {
    let options = Options {
        data: store.root.clone(),
        addons: enabled_addons(store, profile),
        game_path: swofty_core::data::paths::game_folder_view,
        host: None,
    };
    match Service::start(options) {
        Ok(service) => Some(service),
        Err(e) => {
            say("warning", &format!("the render service didn't start: {e}"));
            None
        }
    }
}

/// The folders of the add-ons enabled in `profile`: the only ones whose pages may render.
fn enabled_addons(store: &Store, profile: &str) -> HashMap<String, PathBuf> {
    let Ok(profile) = store.profile(profile) else {
        return HashMap::new();
    };
    profile
        .enabled()
        .map(|id| (id.to_owned(), store.addon_dir(id)))
        .filter(|(_, dir)| dir.is_dir())
        .collect()
}

//! The backend the tests run on: it opens no webview and remembers which slots would have one.

use super::{Area, Skip, Unit};
use gpui_kit::Window;
use std::collections::HashSet;
use std::path::Path;

pub(super) enum Opener {}

impl Opener {
    pub(super) fn open(self) -> Option<View> {
        match self {}
    }
}

pub(super) enum View {}

pub(super) struct Closing;

impl Closing {
    pub(super) fn finish(self) -> bool {
        true
    }
}

#[derive(Default)]
pub(super) struct Backend {
    pub(super) views: HashSet<Unit>,
    pub(super) minimised: bool,
}

impl Backend {
    pub(super) fn start(_: &Window, _: &Path) -> Result<Self, Skip> {
        Err(Skip::Quiet)
    }

    pub(super) fn show(&mut self, unit: Unit, _: &str, _: Area, _: f32) -> Option<Opener> {
        self.views.insert(unit);
        None
    }

    pub(super) fn hide(&mut self, _: Unit) {}

    pub(super) fn close(&mut self, unit: Unit) -> Option<Closing> {
        self.views.remove(&unit).then_some(Closing)
    }

    pub(super) fn adopt(&mut self, _: Unit, view: Option<View>) {
        if let Some(view) = view {
            match view {}
        }
    }

    pub(super) fn moved(&mut self, _: impl Iterator<Item = (Unit, Area)>) {}

    pub(super) fn minimised(&mut self, minimised: bool) {
        self.minimised = minimised;
    }

    pub(super) fn open(&self) -> usize {
        self.views.len()
    }

    pub(super) fn events(&mut self) -> Vec<swofty_ads::Event> {
        Vec::new()
    }
}

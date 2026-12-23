//! The face of a made-up person in their panel: the picture before and after it, their gender, and the pictures
//! read from the player's copy of the game as they are needed.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, h_flex, v_flex};
use gpui_kit::*;
use swofty_core::games::f1_manager_24::career::art::{Art, Face};
use swofty_core::games::f1_manager_24::career::face::Faces;
use swofty_i18n::{tr, trf};

use super::Pictures;
use crate::shell::Shell;
use crate::shell::notices::{Notification, post};
use crate::ui::scale::{Hit, font_px, px};
use crate::ui::theme::Palette;
use crate::ui::{Segmented, label};

/// Which face each person's picture is of, and every face read so far.
#[derive(Default)]
pub(crate) struct Looks {
    art: Option<Arc<Mutex<Art>>>,
    shown: HashMap<i64, Face>,
    /// None for a face the copy has no picture of.
    read: HashMap<Face, Option<Arc<Image>>>,
    reading: bool,
    /// The faces the person in the panel can have.
    picked: Option<(i64, Faces)>,
}

impl Pictures {
    /// Keeps the copy's pictures `art` open for more faces; `faces` are the ones just read from it.
    pub(super) fn opened(&mut self, art: Art, faces: Vec<(i64, Face)>) {
        self.looks.art = Some(Arc::new(Mutex::new(art)));
        self.knows(faces);
    }

    fn knows(&mut self, faces: Vec<(i64, Face)>) {
        for (id, face) in faces {
            self.looks.read.insert(face.clone(), self.faces.get(&id).cloned());
            self.looks.shown.insert(id, face);
        }
    }

    /// Shows each person of `wanted` with their face as it is now, where it is read; gives the faces still to read.
    /// A real person renamed in the editor keeps their photo, as in the game.
    fn settle(&mut self, wanted: Vec<(i64, Face)>) -> HashSet<Face> {
        let mut missing = HashSet::new();
        for (id, face) in wanted {
            let was = self.looks.shown.get(&id);
            let made_up = |f: &Face| matches!(f, Face::Generated { .. });
            if was == Some(&face) || was.is_some_and(|w| !made_up(w) && !made_up(&face)) {
                continue;
            }
            let Some(image) = self.looks.read.get(&face) else {
                missing.insert(face);
                continue;
            };
            match image {
                Some(image) => self.faces.insert(id, image.clone()),
                None => self.faces.remove(&id),
            };
            self.looks.shown.insert(id, face);
        }
        missing
    }
}

impl Shell {
    /// Brings the faces on the page up to date with the career, reading the ones not read yet off the UI thread,
    /// and those next to the face of the person in the panel ahead of time.
    pub(super) fn career_read_faces(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.save_editor.open.as_mut() else {
            return;
        };
        let Some(career) = open.career.as_ref() else {
            return;
        };
        let looks = &mut open.pictures.looks;
        looks.picked = open
            .person
            .and_then(|id| Some((id, career.faces(id).ok().flatten()?)));
        let Some(art) = looks.art.clone() else {
            return;
        };
        let near = looks
            .picked
            .as_ref()
            .map(|(_, f)| [f.step(true), f.step(false), f.as_gender(!f.female)]);
        let Ok(wanted) = career.art_wanted() else {
            return;
        };
        let mut missing = open.pictures.settle(wanted.faces);
        let looks = &mut open.pictures.looks;
        missing.extend(near.into_iter().flatten().filter(|f| !looks.read.contains_key(f)));
        if missing.is_empty() || looks.reading {
            return;
        }
        looks.reading = true;
        let name = open.name.clone();
        let from = art.clone();
        cx.spawn(async move |this, cx| {
            let read: Vec<(Face, Option<Vec<u8>>)> = cx
                .background_executor()
                .spawn(async move {
                    let art = art.lock().unwrap_or_else(|e| e.into_inner());
                    missing
                        .into_iter()
                        .map(|f| {
                            let png = art.face_png(&f);
                            (f, png)
                        })
                        .collect()
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(looks) = this
                    .save_editor
                    .open
                    .as_mut()
                    .filter(|o| o.name == name)
                    .map(|o| &mut o.pictures.looks)
                    .filter(|l| l.art.as_ref().is_some_and(|a| Arc::ptr_eq(a, &from)))
                else {
                    return;
                };
                looks.reading = false;
                looks.read.extend(read.into_iter().map(|(face, png)| {
                    let image = png.map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                    (face, image)
                }));
                this.career_read_faces(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn career_set_face(&mut self, id: i64, face: &Face, cx: &mut Context<Self>) {
        if !self.save_editor.editable() {
            return;
        }
        let Some(career) = self.save_editor.open.as_mut().and_then(|o| o.career.as_mut()) else {
            return;
        };
        if let Err(e) = career.set_face(id, face) {
            post(Notification::warning(e.to_string()), cx);
        }
        self.career_reload(cx);
    }

    /// The panel's rows for a made-up person's face: the one before, the one after, and their gender. None for a
    /// real person.
    pub(super) fn career_face_rows(&self, id: i64, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let looks = &self.save_editor.open.as_ref()?.pictures.looks;
        let (_, faces) = looks.picked.as_ref().filter(|(of, _)| *of == id)?;
        let editable = self.save_editor.editable();
        let step =
            |key: &'static str, icon: IconName, tip: &'static str, face: Face, cx: &mut Context<Self>| {
                Button::new(key)
                    .ghost()
                    .tap_sm()
                    .icon(icon)
                    .tooltip(tip)
                    .disabled(!editable)
                    .on_click(cx.listener(move |this, _, _, cx| this.career_set_face(id, &face, cx)))
            };
        let row = |name: &'static str| {
            h_flex()
                .h(px(34.))
                .gap(px(8.))
                .border_b_1()
                .border_color(p.border_variant)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(font_px(13.))
                        .text_color(p.text_muted)
                        .child(name),
                )
        };
        let place = faces.at().map_or_else(
            || "—".to_owned(),
            |at| trf!("{shown} of {total}", shown = at + 1, total = faces.count()),
        );
        let picture = row(tr("Picture"))
            .child(step(
                "career-face-previous",
                IconName::ChevronLeft,
                tr("Previous face"),
                faces.step(false),
                cx,
            ))
            .child(
                div()
                    .w(px(90.))
                    .text_center()
                    .text_size(font_px(13.))
                    .child(place),
            )
            .child(step(
                "career-face-next",
                IconName::ChevronRight,
                tr("Next face"),
                faces.step(true),
                cx,
            ));
        let pick = |female: bool| {
            let shell = cx.entity();
            let face = faces.as_gender(female);
            let same = faces.female == female;
            move |_: &mut Window, cx: &mut App| {
                if !same {
                    shell.update(cx, |this, cx| this.career_set_face(id, &face, cx));
                }
            }
        };
        let gender = row(tr("Gender")).child(
            Segmented::new("career-face-gender", p)
                .item(tr("Male"), !faces.female, pick(false))
                .item(tr("Female"), faces.female, pick(true)),
        );
        Some(
            v_flex()
                .gap(px(2.))
                .child(label(tr("FACE"), p).pb(px(4.)))
                .child(picture)
                .child(gender)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn made_up(index: i64) -> Face {
        Face::Generated {
            female: false,
            look: 0,
            older: true,
            index,
        }
    }

    fn named(last: &str) -> Face {
        Face::Named {
            first: "Ana".into(),
            last: last.into(),
        }
    }

    fn image(byte: u8) -> Arc<Image> {
        Arc::new(Image::from_bytes(ImageFormat::Png, vec![byte]))
    }

    /// Person 1 is real with a photo, person 2 made up with the face 3; the faces 3 and 4 are read.
    fn pictures() -> Pictures {
        let mut pictures = Pictures::default();
        pictures.faces.insert(1, image(1));
        pictures.faces.insert(2, image(3));
        pictures.knows(vec![(1, named("Real")), (2, made_up(3))]);
        pictures.looks.read.insert(made_up(4), Some(image(4)));
        pictures
    }

    #[test]
    fn a_face_read_before_shows_at_once_and_a_new_one_is_asked_for() {
        let mut pictures = pictures();
        assert!(pictures.settle(vec![(2, made_up(4)), (9, made_up(3))]).is_empty());
        assert_eq!(pictures.faces[&2].bytes(), [4]);
        assert_eq!(pictures.faces[&9].bytes(), [3], "a new person has their picture");
        assert_eq!(
            pictures.settle(vec![(2, made_up(5))]),
            HashSet::from([made_up(5)])
        );
        assert_eq!(
            pictures.faces[&2].bytes(),
            [4],
            "the old one stays until it is read"
        );
        pictures.looks.read.insert(made_up(5), None);
        assert!(pictures.settle(vec![(2, made_up(5))]).is_empty());
        assert!(!pictures.faces.contains_key(&2));
    }

    #[test]
    fn a_renamed_real_person_keeps_their_photo() {
        let mut pictures = pictures();
        assert!(pictures.settle(vec![(1, named("Renamed"))]).is_empty());
        assert_eq!(pictures.faces[&1].bytes(), [1]);
    }
}

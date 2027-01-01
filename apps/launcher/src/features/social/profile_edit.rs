//! Edit profile: the dialog where the player sets their name, handle, bio, colour, team, country and showcase.

use std::collections::{BTreeMap, HashMap};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use swofty_core::catalog::{self, Addon};
use swofty_core::game::GameId;
use swofty_core::social::{Badge, Profile, ProfileEdit, UserCard};
use swofty_i18n::{tr, trf};

use super::profile::{ACCENTS, TEAMS, accent_colour, team};
use crate::shell::Shell;
use crate::ui::Overlay;
use crate::ui::scale::{font_px, line_px, px};
use crate::ui::theme::Palette;

const BIO_MAX: usize = 190;
const SHOWCASE_MAX: usize = 4;
const RESERVED: &[&str] = &[
    "admin",
    "swofty",
    "support",
    "staff",
    "moderator",
    "system",
    "everyone",
    "here",
];

/// The countries the editor offers: ISO code and English name.
pub(crate) const COUNTRIES: &[(&str, &str)] = &[
    ("AR", "Argentina"),
    ("AU", "Australia"),
    ("AT", "Austria"),
    ("BE", "Belgium"),
    ("BR", "Brazil"),
    ("CA", "Canada"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CZ", "Czechia"),
    ("DK", "Denmark"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("DE", "Germany"),
    ("GR", "Greece"),
    ("HU", "Hungary"),
    ("IN", "India"),
    ("ID", "Indonesia"),
    ("IE", "Ireland"),
    ("IT", "Italy"),
    ("JP", "Japan"),
    ("MY", "Malaysia"),
    ("MX", "Mexico"),
    ("MC", "Monaco"),
    ("NL", "Netherlands"),
    ("NZ", "New Zealand"),
    ("NO", "Norway"),
    ("PH", "Philippines"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("RO", "Romania"),
    ("SA", "Saudi Arabia"),
    ("SG", "Singapore"),
    ("ZA", "South Africa"),
    ("KR", "South Korea"),
    ("ES", "Spain"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("TH", "Thailand"),
    ("TR", "Türkiye"),
    ("UA", "Ukraine"),
    ("AE", "United Arab Emirates"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
];

/// The flag emoji of a two-letter country code.
pub(crate) fn flag(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphabetic)
        .filter_map(|c| char::from_u32(0x1F1E6 + u32::from(c.to_ascii_uppercase()) - u32::from('A')))
        .collect()
}

/// The English name of a two-letter country code, or the code itself.
pub(crate) fn country_name(code: &str) -> &str {
    COUNTRIES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map_or(code, |(_, name)| name)
}

/// A field of the editor, for the error shown under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Field {
    Name,
    Handle,
    Bio,
    Accent,
    Team,
    Country,
    Showcase,
}

/// What is wrong with what the player typed, field by field, before anything is sent. The handle is only checked
/// once it differs from `was`'s, and a reserved one is fine for staff, as the server does.
pub(crate) fn check(
    was: &UserCard,
    name: &str,
    handle: &str,
    bio: &str,
    showcase: usize,
) -> BTreeMap<Field, &'static str> {
    let mut wrong = BTreeMap::new();
    let name_len = name.trim().chars().count();
    if !(2..=32).contains(&name_len) {
        wrong.insert(Field::Name, tr("Use 2 to 32 characters."));
    }
    let handle_ok = (3..=20).contains(&handle.len())
        && handle
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !handle.starts_with('_')
        && !handle.ends_with('_');
    let changed = handle != was.handle;
    if changed && !handle_ok {
        wrong.insert(
            Field::Handle,
            tr("Use 3 to 20 lowercase letters, numbers or _. It can't start or end with _."),
        );
    } else if changed && RESERVED.contains(&handle) && !was.badges.contains(&Badge::Staff) {
        wrong.insert(Field::Handle, tr("That handle is reserved."));
    }
    if bio.chars().count() > BIO_MAX {
        wrong.insert(Field::Bio, tr("Keep it to 190 characters."));
    }
    if showcase > SHOWCASE_MAX {
        wrong.insert(Field::Showcase, tr("Pick up to four addons."));
    }
    wrong
}

/// The field a server's error sentence is about, read from what it names.
pub(crate) fn field_of(message: &str) -> Option<Field> {
    let m = message.to_lowercase();
    [
        ("handle", Field::Handle),
        ("bio", Field::Bio),
        ("colour", Field::Accent),
        ("color", Field::Accent),
        ("accent", Field::Accent),
        ("team", Field::Team),
        ("country", Field::Country),
        ("showcase", Field::Showcase),
        ("addon", Field::Showcase),
        ("name", Field::Name),
    ]
    .into_iter()
    .find(|(word, _)| m.contains(word))
    .map(|(_, field)| field)
}

/// The fields of `was` that the editor changed, as the PATCH sends them.
pub(crate) fn changes(was: &Profile, now: &Draft) -> ProfileEdit {
    let differs = |a: &str, b: &str| (a != b).then(|| b.to_owned());
    ProfileEdit {
        name: differs(&was.user.name, now.name.trim()),
        handle: differs(&was.user.handle, &now.handle),
        bio: differs(&was.bio, now.bio.trim()),
        accent: (was.user.accent.as_deref() != Some(now.accent.as_str())).then(|| now.accent.clone()),
        team: (was.team != now.team).then(|| now.team.clone()),
        country: (was.country != now.country).then(|| now.country.clone()),
        showcase: (was.showcase != now.showcase).then(|| now.showcase.clone()),
        ..ProfileEdit::default()
    }
}

/// What the editor holds now, in plain values.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Draft {
    pub(crate) name: String,
    pub(crate) handle: String,
    pub(crate) bio: String,
    pub(crate) accent: String,
    pub(crate) team: Option<String>,
    pub(crate) country: Option<String>,
    pub(crate) showcase: Vec<String>,
}

/// The open Edit profile dialog.
pub(crate) struct Editor {
    was: Profile,
    name: Entity<InputState>,
    handle: Entity<InputState>,
    bio: Entity<TextareaState>,
    search: Entity<InputState>,
    accent: String,
    team: Option<String>,
    country: Option<String>,
    showcase: Vec<String>,
    /// The names of the showcase's addons from another game's catalog, which the shown game's doesn't list.
    elsewhere: HashMap<String, String>,
    errors: BTreeMap<Field, String>,
    general: Option<String>,
    saving: bool,
    _subs: Vec<Subscription>,
}

impl Editor {
    fn draft(&self, cx: &App) -> Draft {
        Draft {
            name: self.name.read(cx).value().to_string(),
            handle: self.handle.read(cx).value().trim().to_lowercase(),
            bio: self.bio.read(cx).value().to_string(),
            accent: self.accent.clone(),
            team: self.team.clone(),
            country: self.country.clone(),
            showcase: self.showcase.clone(),
        }
    }
}

impl Shell {
    /// Opens Edit profile on the player's own profile.
    pub(crate) fn open_profile_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was) = self
            .social
            .profile
            .shown
            .clone()
            .filter(|p| p.friendship == swofty_core::social::Friendship::Me)
        else {
            return;
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(was.user.name.clone()));
        let handle = cx.new(|cx| InputState::new(window, cx).default_value(was.user.handle.clone()));
        let bio = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(tr("A line or two about you"))
                .rows(3)
                .default_value(was.bio.clone())
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search addons")));
        let changed = |_: &mut Shell,
                       _: &Entity<InputState>,
                       e: &InputEvent,
                       _: &mut Window,
                       cx: &mut Context<Shell>| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        };
        let bio_changed = |_: &mut Shell,
                           _: &Entity<TextareaState>,
                           e: &InputEvent,
                           _: &mut Window,
                           cx: &mut Context<Shell>| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        };
        let subs = vec![
            cx.subscribe_in(&name, window, changed),
            cx.subscribe_in(&handle, window, changed),
            cx.subscribe_in(&search, window, changed),
            cx.subscribe_in(&bio, window, bio_changed),
        ];
        window.focus(&name.focus_handle(cx), cx);
        let elsewhere = self.other_game_names(&was.showcase);
        self.social.editor = Some(Editor {
            accent: was.user.accent.clone().unwrap_or_else(|| ACCENTS[0].to_owned()),
            team: was.team.clone(),
            country: was.country.clone(),
            showcase: was.showcase.clone(),
            elsewhere,
            was,
            name,
            handle,
            bio,
            search,
            errors: BTreeMap::new(),
            general: None,
            saving: false,
            _subs: subs,
        });
        cx.notify();
    }

    /// The names of the addons of `ids` the shown game's catalog doesn't list, from the other games' catalogs: the
    /// one kept from the game shown before, else the one saved on disk.
    fn other_game_names(&self, ids: &[String]) -> HashMap<String, String> {
        let missing: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| !self.browser.has(id))
            .collect();
        let mut names = HashMap::new();
        if missing.is_empty() {
            return names;
        }
        let root = &self.store.root;
        for game in GameId::ALL.into_iter().filter(|g| *g != self.browser.game) {
            let saved: Vec<Addon>;
            let addons = match self.games.parked.as_ref().filter(|b| b.game == game) {
                Some(b) => &b.addons,
                None => {
                    let feed = match swofty_core::games::def(game).addons {
                        Some(shelf) => shelf.feed(root),
                        None => catalog::Feed::f1_25(root),
                    };
                    saved = feed.cached().unwrap_or_default();
                    &saved
                }
            };
            names.extend(
                addons
                    .iter()
                    .filter(|a| missing.contains(&a.id.as_str()))
                    .map(|a| (a.id.clone(), a.name.clone())),
            );
        }
        names
    }

    fn close_profile_editor(&mut self, cx: &mut Context<Self>) {
        if self.social.editor.as_ref().is_some_and(|e| e.saving) {
            return;
        }
        self.social.editor = None;
        cx.notify();
    }

    fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.social.editor.as_mut().filter(|e| !e.saving)
    }

    fn save_profile(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.social.editor.as_ref().filter(|e| !e.saving) else {
            return;
        };
        let draft = editor.draft(cx);
        let wrong = check(
            &editor.was.user,
            &draft.name,
            &draft.handle,
            &draft.bio,
            draft.showcase.len(),
        );
        let edit = changes(&editor.was, &draft);
        let Some(editor) = self.social.editor.as_mut() else {
            return;
        };
        editor.errors = wrong.into_iter().map(|(f, m)| (f, m.to_owned())).collect();
        editor.general = None;
        if !editor.errors.is_empty() {
            cx.notify();
            return;
        }
        if edit == ProfileEdit::default() {
            self.social.editor = None;
            cx.notify();
            return;
        }
        if super::mock() {
            if let Some(shown) = self.social.profile.shown.as_mut() {
                apply(shown, &draft);
            }
            self.social.editor = None;
            cx.notify();
            return;
        }
        let Some(client) = super::client(self) else {
            return;
        };
        let Some(editor) = self.social.editor.as_mut() else {
            return;
        };
        let token = self.social.token.clone();
        let root = self.store.root.clone();
        editor.saving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let profile = client.patch_me(&edit)?;
                    swofty_core::home::remember_profile_name(&root, &profile.user.id, &profile.user.name);
                    Ok::<_, swofty_core::social::client::SocialError>(profile)
                })
                .await;
            this.update(cx, |s, cx| {
                if s.social.token != token {
                    return;
                }
                match saved {
                    Ok(profile) => {
                        s.social.data.me = Some(profile.clone());
                        s.social.profile.shown = Some(profile);
                        s.social.editor = None;
                    }
                    Err(e) => {
                        if let Some(editor) = s.social.editor.as_mut() {
                            editor.saving = false;
                            let message = e.to_string();
                            match field_of(&message) {
                                Some(field) => {
                                    editor.errors.insert(field, message);
                                }
                                None => editor.general = Some(message),
                            }
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Edit profile dialog while it is open.
    pub(crate) fn profile_editor(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = self.social.editor.as_ref()?;
        let draft = e.draft(cx);
        let saving = e.saving;
        let error = |field: Field| {
            e.errors.get(&field).map(|m| {
                h_flex()
                    .gap(px(6.))
                    .items_start()
                    .text_size(font_px(12.))
                    .line_height(line_px(16.))
                    .text_color(p.error)
                    .child(
                        Icon::new(IconName::CircleAlert)
                            .size(px(13.))
                            .mt(px(1.5))
                            .flex_shrink_0()
                            .text_color(p.error),
                    )
                    .child(div().flex_1().min_w_0().child(m.clone()))
            })
        };
        let hint = |text: String| {
            div()
                .text_size(font_px(12.))
                .text_color(p.text_placeholder)
                .child(text)
        };
        let field = |caption: String, control: AnyElement, below: Vec<AnyElement>| {
            v_flex()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(font_px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.text_muted)
                        .child(caption),
                )
                .child(control)
                .children(below)
        };
        let email = self.account.session.as_ref().is_some_and(|s| s.is_email());
        let avatar = h_flex()
            .gap(px(14.))
            .items_center()
            .child(self.person_face(&e.was.user.id, &draft.name, e.was.user.avatar.as_deref(), 56., p))
            .child(if email {
                h_flex()
                    .gap(px(8.))
                    .child(
                        Button::new("profile-edit-picture")
                            .outline()
                            .small()
                            .icon(IconName::Upload)
                            .label(if e.was.user.avatar.is_some() {
                                tr("Change")
                            } else {
                                tr("Upload")
                            })
                            .disabled(saving || self.account.picture_busy)
                            .on_click(cx.listener(|this, _, window, cx| this.pick_picture(window, cx))),
                    )
                    .when(e.was.user.avatar.is_some(), |d| {
                        d.child(
                            Button::new("profile-edit-picture-remove")
                                .ghost()
                                .small()
                                .label(tr("Remove"))
                                .disabled(saving || self.account.picture_busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    crate::shell::account::Account::set_picture(this, None, cx)
                                })),
                        )
                    })
                    .into_any_element()
            } else {
                v_flex()
                    .gap(px(2.))
                    .child(div().text_size(font_px(13.)).child(tr("Your Discord picture")))
                    .child(hint(tr("It changes when you change it on Discord.").to_owned()))
                    .into_any_element()
            });
        let bio_len = draft.bio.chars().count();
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .child(avatar)
            .child(field(
                tr("Display name").to_owned(),
                Input::new(&e.name).disabled(saving).into_any_element(),
                error(Field::Name)
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .collect(),
            ))
            .child(field(
                tr("Handle").to_owned(),
                Input::new(&e.handle)
                    .prefix(div().text_color(p.text_placeholder).child("@"))
                    .disabled(saving)
                    .into_any_element(),
                vec![error(Field::Handle).map_or_else(
                    || hint(tr("You can change this once every 30 days.").to_owned()).into_any_element(),
                    IntoElement::into_any_element,
                )],
            ))
            .child(field(
                tr("Bio").to_owned(),
                Textarea::new(&e.bio).disabled(saving).into_any_element(),
                vec![
                    h_flex()
                        .gap(px(8.))
                        .child(div().flex_1().children(error(Field::Bio)))
                        .child(
                            div()
                                .text_size(font_px(12.))
                                .text_color(if bio_len > BIO_MAX {
                                    p.error
                                } else {
                                    p.text_placeholder
                                })
                                .child(format!("{bio_len}/{BIO_MAX}")),
                        )
                        .into_any_element(),
                ],
            ));
        let swatches = h_flex().gap(px(8.)).children(ACCENTS.iter().map(|hex| {
            let on = draft.accent == *hex;
            let colour = accent_colour(Some(hex), p);
            let pick = (*hex).to_owned();
            div()
                .id(SharedString::from(format!("profile-accent-{hex}")))
                .size(px(30.))
                .rounded_full()
                .p(px(3.))
                .border_2()
                .border_color(if on { p.text } else { gpui_kit::transparent_black() })
                .cursor_pointer()
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(colour)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.child(Icon::new(IconName::Check).size(px(13.)).text_color(p.on_accent))
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(e) = this.editor_mut() {
                        e.accent = pick.clone();
                        cx.notify();
                    }
                }))
        }));
        let right = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .child(field(
                tr("Colour").to_owned(),
                swatches.into_any_element(),
                error(Field::Accent)
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .collect(),
            ))
            .child(field(
                match self.games.active {
                    GameId::F1_25 | GameId::F1Manager24 => tr("Favourite team").to_owned(),
                    GameId::Overcooked2 => tr("Favourite F1 team").to_owned(),
                },
                self.team_select(draft.team.as_deref(), saving, p, cx),
                error(Field::Team)
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .collect(),
            ))
            .child(field(
                tr("Country").to_owned(),
                self.country_select(draft.country.as_deref(), saving, p, cx),
                error(Field::Country)
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .collect(),
            ))
            .child(field(
                trf!(
                    "Showcase · {count}/{max}",
                    count = draft.showcase.len(),
                    max = SHOWCASE_MAX
                ),
                self.showcase_picker(e, &draft.showcase, saving, p, cx),
                error(Field::Showcase)
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .collect(),
            ));
        let card = v_flex()
            .w(px(720.))
            .max_w_full()
            .gap(px(18.))
            .p(px(24.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.border_variant)
            .child(
                h_flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(font_px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("Edit profile")),
                            )
                            .child(hint(
                                tr("Who can add or message you lives in Settings › Privacy & social.")
                                    .to_owned(),
                            )),
                    )
                    .child(
                        Button::new("profile-edit-close")
                            .ghost()
                            .small()
                            .icon(IconName::X)
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, _, cx| this.close_profile_editor(cx))),
                    ),
            )
            .child(h_flex().gap(px(24.)).items_start().child(left).child(right))
            .children(e.general.clone().map(|m| {
                h_flex()
                    .p(px(10.))
                    .gap(px(8.))
                    .rounded(px(8.))
                    .bg(p.error.opacity(0.12))
                    .border_1()
                    .border_color(p.error.opacity(0.35))
                    .text_size(font_px(13.))
                    .text_color(p.error)
                    .child(Icon::new(IconName::CircleAlert).size(px(16.)).text_color(p.error))
                    .child(m)
            }))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        Button::new("profile-edit-cancel")
                            .outline()
                            .label(tr("Cancel"))
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, _, cx| this.close_profile_editor(cx))),
                    )
                    .child(
                        Button::new("profile-edit-save")
                            .primary()
                            .label(if saving { tr("Saving…") } else { tr("Save") })
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, _, cx| this.save_profile(cx))),
                    ),
            );
        let shell = cx.entity().downgrade();
        Some(
            Overlay::new("profile-editor")
                .below_title_bar()
                .scrolls()
                .on_dismiss(move |_, cx| {
                    shell.update(cx, |s, cx| s.close_profile_editor(cx)).ok();
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn team_select(
        &self,
        picked: Option<&str>,
        saving: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = cx.entity().downgrade();
        let current = picked.and_then(team);
        Button::new("profile-edit-team")
            .outline()
            .w_full()
            .justify_start()
            .disabled(saving)
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .w(px(6.))
                            .h(px(16.))
                            .rounded(px(2.))
                            .bg(current.map_or(p.border, |(_, c)| c)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_color(if current.is_some() {
                                p.text
                            } else {
                                p.text_placeholder
                            })
                            .child(current.map_or(tr("No favourite team"), |(name, _)| name)),
                    )
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    ),
            )
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let none = shell.clone();
                let menu = menu.item(PopupMenuItem::new(tr("No favourite team")).on_click(
                    move |_, _, cx| {
                        none.update(cx, |s, cx| s.pick_team(None, cx)).ok();
                    },
                ));
                TEAMS.iter().fold(menu, |menu, (key, name, _)| {
                    let (shell, key) = (shell.clone(), (*key).to_owned());
                    menu.item(PopupMenuItem::new(*name).on_click(move |_, _, cx| {
                        shell.update(cx, |s, cx| s.pick_team(Some(key.clone()), cx)).ok();
                    }))
                })
            })
            .into_any_element()
    }

    fn pick_team(&mut self, team: Option<String>, cx: &mut Context<Self>) {
        if let Some(e) = self.editor_mut() {
            e.team = team;
            cx.notify();
        }
    }

    fn country_select(
        &self,
        picked: Option<&str>,
        saving: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = cx.entity().downgrade();
        Button::new("profile-edit-country")
            .outline()
            .w_full()
            .justify_start()
            .disabled(saving)
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .children(picked.map(|c| div().child(flag(c))))
                    .child(
                        div()
                            .flex_1()
                            .text_color(if picked.is_some() {
                                p.text
                            } else {
                                p.text_placeholder
                            })
                            .child(
                                picked.map_or_else(
                                    || tr("No country").to_owned(),
                                    |c| country_name(c).to_owned(),
                                ),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(px(14.))
                            .text_color(p.text_placeholder),
                    ),
            )
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let none = shell.clone();
                let menu = menu.max_h(px(320.)).scrollable(true).item(
                    PopupMenuItem::new(tr("No country")).on_click(move |_, _, cx| {
                        none.update(cx, |s, cx| s.pick_country(None, cx)).ok();
                    }),
                );
                COUNTRIES.iter().fold(menu, |menu, (code, name)| {
                    let (shell, code) = (shell.clone(), (*code).to_owned());
                    menu.item(PopupMenuItem::new(format!("{}  {name}", flag(&code))).on_click(
                        move |_, _, cx| {
                            shell
                                .update(cx, |s, cx| s.pick_country(Some(code.clone()), cx))
                                .ok();
                        },
                    ))
                })
            })
            .into_any_element()
    }

    fn pick_country(&mut self, country: Option<String>, cx: &mut Context<Self>) {
        if let Some(e) = self.editor_mut() {
            e.country = country;
            cx.notify();
        }
    }

    fn showcase_picker(
        &self,
        e: &Editor,
        picked: &[String],
        saving: bool,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chips = h_flex().flex_wrap().gap(px(6.)).children(picked.iter().map(|id| {
            let name = self
                .browser
                .find(id)
                .map(|a| a.name.clone())
                .or_else(|| e.elsewhere.get(id).cloned())
                .unwrap_or_else(|| id.clone());
            let drop = id.clone();
            h_flex()
                .h(px(26.))
                .pl(px(10.))
                .pr(px(4.))
                .gap(px(4.))
                .items_center()
                .rounded(px(999.))
                .bg(p.selected)
                .border_1()
                .border_color(p.border)
                .text_size(font_px(12.))
                .child(div().max_w(px(220.)).truncate().child(name))
                .child(
                    Button::new(SharedString::from(format!("profile-showcase-drop-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::X)
                        .disabled(saving)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(e) = this.editor_mut() {
                                e.showcase.retain(|x| *x != drop);
                                cx.notify();
                            }
                        })),
                )
        }));
        let query = e.search.read(cx).value().trim().to_lowercase();
        let full = picked.len() >= SHOWCASE_MAX;
        let results: Vec<AnyElement> = if query.chars().count() < 2 {
            Vec::new()
        } else {
            self.browser
                .addons
                .iter()
                .filter(|a| a.name.to_lowercase().contains(&query) || a.id.contains(&query))
                .filter(|a| !picked.contains(&a.id))
                .take(5)
                .map(|a| {
                    let add = a.id.clone();
                    h_flex()
                        .px(px(10.))
                        .py(px(6.))
                        .gap(px(10.))
                        .items_center()
                        .border_t_1()
                        .border_color(p.border_variant)
                        .children(self.catalog_icon_of(&a.id, 22., p))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_px(13.))
                                .child(a.name.clone()),
                        )
                        .child(
                            Button::new(SharedString::from(format!("profile-showcase-add-{}", a.id)))
                                .outline()
                                .xsmall()
                                .label(tr("Add"))
                                .disabled(saving || full)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(e) = this.editor_mut()
                                        && e.showcase.len() < SHOWCASE_MAX
                                    {
                                        e.showcase.push(add.clone());
                                        cx.notify();
                                    }
                                })),
                        )
                        .into_any_element()
                })
                .collect()
        };
        v_flex()
            .gap(px(8.))
            .when(!picked.is_empty(), |d| d.child(chips))
            .when(full, |d| {
                d.child(
                    div()
                        .text_size(font_px(12.))
                        .text_color(p.text_placeholder)
                        .child(tr("Your showcase is full. Remove one to add another.")),
                )
            })
            .child(
                v_flex()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(p.border_variant)
                    .overflow_hidden()
                    .child(
                        Input::new(&e.search)
                            .prefix(
                                Icon::new(IconName::Search)
                                    .size(px(14.))
                                    .text_color(p.text_placeholder),
                            )
                            .appearance(false)
                            .disabled(saving || full),
                    )
                    .children(results),
            )
            .into_any_element()
    }
}

fn apply(shown: &mut Profile, d: &Draft) {
    shown.user.name = d.name.trim().to_owned();
    shown.user.handle.clone_from(&d.handle);
    shown.bio = d.bio.trim().to_owned();
    shown.user.accent = Some(d.accent.clone());
    shown.team.clone_from(&d.team);
    shown.country.clone_from(&d.country);
    shown.showcase.clone_from(&d.showcase);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn checks_name_handle_bio_and_showcase() {
        let was = UserCard {
            handle: "jordi".into(),
            ..UserCard::default()
        };
        let check =
            |name: &str, handle: &str, bio: &str, showcase: usize| check(&was, name, handle, bio, showcase);
        assert!(check("Swofty", "swofty_1", "hi", 4).is_empty());
        let wrong = check("S", "_bad", &"x".repeat(191), 5);
        assert_eq!(
            wrong.keys().copied().collect::<Vec<_>>(),
            vec![Field::Name, Field::Handle, Field::Bio, Field::Showcase]
        );
        assert!(check("Jo", "Caps", "", 0).contains_key(&Field::Handle));
        assert!(check("Jo", "ab", "", 0).contains_key(&Field::Handle));
        assert_eq!(
            check("Jo", "staff", "", 0).get(&Field::Handle),
            Some(&"That handle is reserved.")
        );
    }

    #[test]
    fn a_reserved_handle_you_already_have_or_staff_pick_saves() {
        let mut was = UserCard {
            handle: "swofty".into(),
            ..UserCard::default()
        };
        assert!(check(&was, "Swofty", "swofty", "", 0).is_empty());
        assert!(check(&was, "Swofty", "staff", "", 0).contains_key(&Field::Handle));
        was.badges.push(Badge::Staff);
        assert!(check(&was, "Swofty", "staff", "", 0).is_empty());
        assert!(check(&was, "Swofty", "Staff", "", 0).contains_key(&Field::Handle));
    }

    #[test]
    fn server_errors_find_their_field() {
        assert_eq!(field_of("That handle is taken."), Some(Field::Handle));
        assert_eq!(field_of("Your bio is too long."), Some(Field::Bio));
        assert_eq!(field_of("Pick one of the eight colours."), Some(Field::Accent));
        assert_eq!(field_of("Names must be 2 to 32 characters."), Some(Field::Name));
        assert_eq!(field_of("Slow down."), None);
    }

    #[test]
    fn only_changed_fields_are_sent() {
        let was = swofty_core::social::mock::me(1_765_500_000).profile;
        let mut draft = Draft {
            name: was.user.name.clone(),
            handle: was.user.handle.clone(),
            bio: was.bio.clone(),
            accent: was.user.accent.clone().unwrap(),
            team: was.team.clone(),
            country: was.country.clone(),
            showcase: was.showcase.clone(),
        };
        assert_eq!(changes(&was, &draft), ProfileEdit::default());
        draft.team = None;
        draft.bio = "  new  ".into();
        let edit = changes(&was, &draft);
        assert_eq!(edit.team, Some(None));
        assert_eq!(edit.bio.as_deref(), Some("new"));
        assert!(edit.name.is_none() && edit.showcase.is_none());
    }

    #[test]
    fn flags_and_country_names() {
        assert_eq!(flag("AU"), "\u{1F1E6}\u{1F1FA}");
        assert_eq!(country_name("nz"), "New Zealand");
        assert_eq!(country_name("XX"), "XX");
    }
}

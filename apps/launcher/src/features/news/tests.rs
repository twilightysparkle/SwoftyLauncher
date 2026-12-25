use super::feed::{Fetched, Post, Trouble, embedded, format_date, image_format, merge, parse};
use super::state::{News, NewsScroll, StackedRow};
use super::view::{changelog_head, tight_hero};
use crate::ui::scale::{MIN_WINDOW_HEIGHT, PC_SCALE, px};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, Window, div,
};

fn post(id: &str, date: &str) -> Post {
    Post {
        id: id.into(),
        kind: id.split('/').next().unwrap_or_default().into(),
        title: id.into(),
        date: date.into(),
        summary: String::new(),
        image: None,
        url: None,
        body: String::new(),
    }
}

#[test]
fn embeds_the_posts_in_full_and_the_release_notes_newest_first() {
    let posts = embedded();
    let news = posts.iter().find(|p| p.id == "news/1.3.0").unwrap();
    assert_eq!(news.kind, "news");
    assert!(
        news.body
            .starts_with("Swofty Launcher 1.3.0 makes everything an addon.")
    );
    assert!(news.body.contains("## Thank you, Team Simplified"));
    assert!(posts.windows(2).all(|w| w[0].date >= w[1].date));
    let notes = posts.iter().find(|p| p.id == "release/1.2.5").unwrap();
    assert_eq!(notes.title, "Swofty Launcher 1.2.5");
    assert_eq!(notes.version(), "1.2.5");
    assert_eq!(
        notes.url.as_deref(),
        Some("https://launcher.swofty.net/releases/1.2.5")
    );
    assert!(!notes.summary.is_empty() && !notes.date.is_empty() && notes.body.is_empty());
}

#[test]
fn merges_by_id_and_sorts_by_date_then_version() {
    let mut base = vec![
        post("release/1.2.9", "2026-10-21"),
        post("release/1.2.10", "2026-10-21"),
        post("news/hello", "2026-10-21"),
    ];
    base[2].body = "kept".into();
    let mut newer = vec![
        post("release/1.2.9", "2026-10-21"),
        post("news/hello", "2026-10-21"),
    ];
    newer[0].summary = "fresh".into();
    let merged = merge(base, newer);
    let ids: Vec<&str> = merged.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["news/hello", "release/1.2.10", "release/1.2.9"]);
    assert_eq!(merged[2].summary, "fresh");
    assert_eq!(merged[0].body, "kept");
}

#[test]
fn reads_new_and_old_feeds() {
    let posts = parse(r#"{"posts":[{"id":"news/a","title":"A","extra":1}],"version":2}"#).unwrap();
    assert_eq!(posts[0].title, "A");
    assert!(posts[0].body.is_empty());
    let posts = parse(r###"{"posts":[{"id":"news/b","kind":"news","title":"B","body":"## Hi\n\n- one"}]}"###)
        .unwrap();
    assert_eq!(posts[0].body, "## Hi\n\n- one");
    assert!(parse("<html>").is_none());
}

#[test]
fn says_why_the_latest_news_is_missing() {
    let mut news = News::load(std::path::Path::new("/nonexistent"));
    assert_eq!(
        news.subtitle(),
        "Offline · showing the news that came with this version"
    );
    news.trouble = Some(Trouble::Failed);
    assert_eq!(
        news.subtitle(),
        "Couldn't load the latest news · showing the news that came with this version"
    );
    news.saved = true;
    news.trouble = Some(Trouble::Offline);
    assert_eq!(news.subtitle(), "Offline · showing the news saved last time");
    news.live = true;
    assert_eq!(news.subtitle(), "");
}

#[test]
fn formats_dates() {
    assert_eq!(format_date("2026-10-22"), "22 October 2026");
    assert_eq!(format_date("soon"), "soon");
}

#[test]
fn knows_image_formats() {
    assert!(image_format(b"\x89PNG\r\n").is_some());
    assert!(image_format(b"<svg").is_none());
}

#[test]
fn the_smallest_window_makes_the_banner_compact_only_under_a_status_strip() {
    let height = MIN_WINDOW_HEIGHT / PC_SCALE;
    assert!(!tight_hero(height, false));
    assert!(tight_hero(height - 65., false));
    assert!(!tight_hero(900. / PC_SCALE - 65., false));
}

#[test]
fn stacked_sync_tracks_banner_visibility() {
    let news = News::load(std::path::Path::new("/nonexistent"));
    let mut scroll = NewsScroll::default();

    scroll.sync(&news, false, true, true);
    let initial = scroll.stacked_rows.len();
    assert!(matches!(scroll.stacked_rows.get(1), Some(StackedRow::Banner)));
    assert_eq!(scroll.stacked.item_count(), initial);

    scroll.sync(&news, false, true, false);
    assert_eq!(scroll.stacked_rows.len(), initial - 1);
    assert!(!matches!(scroll.stacked_rows.get(1), Some(StackedRow::Banner)));
    assert_eq!(scroll.stacked.item_count(), initial - 1);

    scroll.sync(&news, false, true, true);
    assert_eq!(scroll.stacked_rows.len(), initial);
    assert!(matches!(scroll.stacked_rows.get(1), Some(StackedRow::Banner)));
    assert_eq!(scroll.stacked.item_count(), initial);
}

#[test]
fn a_news_check_bumps_the_revision_only_when_the_posts_change() {
    let mut news = News::load(std::path::Path::new("/nonexistent"));
    news.fetching = true;
    let revision = news.revision;
    let same = news.posts.clone();
    news.took_fetch(Fetched {
        posts: Some(same),
        images: Vec::new(),
        error: None,
    });
    assert!(!news.fetching);
    assert!(news.live);
    assert_eq!(news.revision, revision);
    news.took_fetch(Fetched {
        posts: Some(vec![post("news/new", "2026-11-18")]),
        images: Vec::new(),
        error: None,
    });
    assert_eq!(news.revision, revision.wrapping_add(1));
    assert_eq!(news.posts.len(), 1);
}

struct ChangelogCard {
    title: &'static str,
    releases: &'static str,
    width: f32,
}

impl Render for ChangelogCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::theme::palette(cx);
        let refresh = div()
            .debug_selector(|| "changelog-refresh".into())
            .flex_shrink_0()
            .size(px(34.));
        div().flex().child(
            div()
                .debug_selector(|| "changelog-card".into())
                .flex_shrink_0()
                .w(px(self.width))
                .child(changelog_head(self.title, self.releases.to_owned(), p, refresh)),
        )
    }
}

/// Text in a test is as wide as in a font whose every letter takes 0.6 of its size.
#[gpui_kit::test]
fn the_changelog_heading_stays_in_its_card_in_every_language(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::ui::theme::init(cx);
    });
    let texts = [
        ("Changelogs", "505 releases"),
        ("Changelogs", "505 Releases"),
        ("Registros de cambios", "505 versiones"),
        ("Notas de versão", "505 versões"),
        ("Изменения", "Выпусков: 505"),
    ];
    for (title, releases) in texts {
        for width in [280., 380.] {
            let (_, cx) = cx.add_window_view(|_, _| ChangelogCard {
                title,
                releases,
                width,
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let card = cx.debug_bounds("changelog-card").unwrap();
            for part in ["changelog-title", "changelog-count", "changelog-refresh"] {
                let at = cx.debug_bounds(part).unwrap();
                assert!(
                    at.left() >= card.left() && at.right() <= card.right() - px(24.),
                    "{part} of {title:?} leaves a card {width} wide"
                );
            }
        }
    }
}

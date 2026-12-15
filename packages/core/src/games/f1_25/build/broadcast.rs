//! The race broadcast is selected by currentTrack in game/eca.xml in NeFS. A new
//! TrackVideo row alone never schedules a shot. The launcher can read the stock
//! script and check clips here, but the core only knows the final stat IDs at boot.
//! Keep the stock bytes between the insertion points. The core wraps each set of
//! actions in one condition for the track that actually got a row.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use roxmltree::{Document, Node};
use serde::Serialize;

use super::Built;
use super::tracks::Tracks;
use crate::tracks::{Placed, Slot, TrackVideo};
use crate::{Error, Result, formats_at, io_err};

const ECA: &str = "game/eca.xml";
const PLAN: &str = "swofty/registry/track-intros.json";
const F1: &str = "SessionIntro_Standard";
const WORLD: &str = "SessionIntro_F1WRace";
const F2: &str = "SessionIntro_F2";

#[cfg(test)]
#[path = "tests/broadcast.rs"]
mod tests;

#[derive(Serialize)]
struct Broadcast<'a> {
    version: u8,
    sections: Vec<Section<'a>>,
    tail: &'a str,
}

#[derive(Serialize)]
struct Section<'a> {
    stock: &'a str,
    occupied: Vec<u8>,
    tracks: BTreeMap<&'a str, Shots<'a>>,
}

#[derive(Serialize)]
struct Shots<'a> {
    code: &'a str,
    actions: String,
}

fn stock(game: &Path) -> Result<String> {
    let path = game.join(crate::GAME_EXE);
    let mut exe = File::open(&path).map_err(io_err(&path))?;
    let archive = swofty_formats::nefs::Archive::open_exe(&mut exe).map_err(formats_at(&path))?;
    let entry = archive
        .entry(ECA)
        .ok_or_else(|| Error::Other(format!("{ECA} missing from NeFS")))?;
    let path = game.join(&archive.volume);
    let mut data = File::open(&path).map_err(io_err(&path))?;
    let bytes = archive.read(entry, &mut data).map_err(formats_at(&path))?;
    String::from_utf8(bytes).map_err(|e| Error::Other(format!("{ECA}: {e}")))
}

fn field<'a>(action: Node<'a, '_>, name: &str) -> Option<&'a str> {
    action
        .children()
        .find(|n| n.has_tag_name("Attribute") && n.attribute("name") == Some(name))?
        .attribute("value")
}

// Use the game's own opening, weather shot and map player. Some tracks have shortened
// intros, an animation instead of a camera, or no video. Pick the normal race layout.
fn template<'a, 'i>(
    group: Node<'a, 'i>,
    camera: &str,
    ui: &str,
    voice: Option<&str>,
) -> Result<Node<'a, 'i>> {
    group
        .descendants()
        .find(|n| {
            n.has_tag_name("GameAction")
                && field(*n, "CameraSequence") == Some(camera)
                && field(*n, "UISequence") == Some(ui)
                && matches!(field(*n, "AnimSequence"), Some("" | "not set"))
                && n.descendants()
                    .find(|v| v.has_tag_name("VO") && v.has_attribute("value"))
                    .and_then(|v| v.attribute("value"))
                    == voice
                && match ui {
                    "track_intro" => {
                        field(*n, "SceneLength").and_then(|s| s.parse::<f32>().ok()) == Some(18.0)
                    }
                    "weather_intro" => n.attribute("type") == Some("Filler"),
                    _ => field(*n, "VideoSequence").is_some_and(|p| p.starts_with("track_map/")),
                }
        })
        .ok_or_else(|| {
            Error::Other(format!(
                "{ECA}: no {camera} shot in {}",
                group.attribute("name").unwrap_or_default()
            ))
        })
}

const OPEN: &str = "Establishing_Sequence_R";
const WEATHER: &str = "Intro_Filler";
const MAP: &str = "Standard_Filler_03";

// Some packages ship camera placements but no race event to select them. A
// missing camera leaves the cockpit underneath the title. In that case use
// the game's own grid scenes. Only inspect the small event nodes, never the
// track geometry. A name match cannot prove that the linked camera is valid.
type MissingCameras = BTreeMap<String, Vec<&'static str>>;

fn missing(nodes: &[Vec<u8>]) -> Vec<&'static str> {
    let contains = |node: &[u8], key: &str| {
        node.windows(key.len())
            .any(|s| s.eq_ignore_ascii_case(key.as_bytes()))
    };
    [OPEN, WEATHER, MAP]
        .into_iter()
        .filter(|camera| {
            !nodes.iter().any(|node| {
                contains(node, camera)
                    && contains(node, "CameraSequenceStarted")
                    && contains(node, "Camera_ChangeCamera")
            })
        })
        .collect()
}

fn cameras(tracks: &Tracks, built: &mut Built) -> MissingCameras {
    let mut result = BTreeMap::new();
    for (dir, pkg, _) in &tracks.kept {
        let Some(v) = tracks
            .videos
            .iter()
            .find(|v| v.code == pkg.track_code && (wants(v, F1) || wants(v, F2)))
        else {
            continue;
        };
        let erp = dir.join(&pkg.erp);
        let nodes = swofty_formats::erp::Erp::read_matching(&erp, |name| name.ends_with(".wep?event_graph"))
            .and_then(|events| {
                events
                    .into_iter()
                    .flat_map(|e| e.fragments)
                    .filter(|f| f.name == *b"node")
                    .map(|f| f.data())
                    .collect::<swofty_formats::Result<Vec<_>>>()
            });
        match nodes {
            Ok(nodes) => {
                let mut absent = missing(&nodes);
                if !v
                    .placed
                    .iter()
                    .any(|p| matches!(p.slot, Slot::Intro | Slot::Intro26 | Slot::IntroF2))
                {
                    absent.retain(|name| *name != MAP);
                }
                if !absent.is_empty() {
                    built.lines.push(format!(
                        "track {}: no {} in its camera graph, using grid shots",
                        v.id,
                        absent.join(", ")
                    ));
                    result.insert(v.code.clone(), absent);
                }
            }
            Err(e) => built.warnings.push(format!(
                "track {}: cannot check the intro cameras, using standard sequences: {e}",
                v.id
            )),
        }
    }
    result
}

// Preserve the attributes, offsets and camera bindings of this installation. The keys
// are unique to the added track. TrackIntro speech only has circuit-specific lines,
// so time a map manually instead of waiting for a voice line that cannot be chosen.
fn shot(
    xml: &str,
    node: Node<'_, '_>,
    key: &str,
    clip: Option<&Placed>,
    missing_cameras: &[&str],
) -> Result<String> {
    let missing = || Error::Other(format!("{ECA}: incomplete race shot {key}"));
    let mut edits = vec![(
        node.attribute_node("key").ok_or_else(missing)?.range_value(),
        key.to_owned(),
    )];
    let mut attrs = Vec::new();
    let camera = field(node, "CameraSequence").ok_or_else(missing)?;
    if missing_cameras.contains(&camera) {
        let (anim, driver) = match camera {
            OPEN => ("r_grid3_07", "Player"),
            WEATHER => ("r_grid3_06", "DriverInPole"),
            _ => ("r_grid3_01", "Player"),
        };
        attrs.extend([
            ("CameraSequence", String::new()),
            ("AnimSequence", anim.into()),
            ("AnimCameraNb", "99".into()),
            ("DriverContext", driver.into()),
            ("CameraSeqOffset", "0".into()),
        ]);
    }
    if let Some(clip) = clip {
        let path = clip.game_path.strip_prefix("videos/").ok_or_else(missing)?;
        let seconds = clip.seconds.ok_or_else(missing)?;
        let vo = node
            .children()
            .find(|n| n.has_tag_name("VO"))
            .ok_or_else(missing)?;
        edits.push((vo.range(), "<VO />".into()));
        attrs.extend([
            ("VideoSequence", path.to_owned()),
            ("PlayMode", "manual".into()),
            ("VideoSeqOffset", "1.5".into()),
            ("WaitForVideo", "0".into()),
            ("VideoLength", seconds.to_string()),
            ("SceneLength", (seconds + 2).to_string()),
        ]);
    }
    for (attr, value) in attrs {
        let at = node
            .children()
            .find(|n| n.has_tag_name("Attribute") && n.attribute("name") == Some(attr))
            .and_then(|n| n.attribute_node("value"))
            .ok_or_else(missing)?;
        edits.push((at.range_value(), value));
    }
    let base = node.range().start;
    let mut text = xml[node.range()].to_owned();
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (r, value) in edits {
        text.replace_range(r.start - base..r.end - base, &value);
    }
    Ok(text)
}

fn clip(v: &TrackVideo, slot: Slot) -> Option<&Placed> {
    v.placed.iter().find(|p| p.slot == slot)
}

fn wants(v: &TrackVideo, series: &str) -> bool {
    if series == F2 {
        v.f2_intro()
    } else {
        v.broadcast_intro || clip(v, Slot::Intro).is_some() || clip(v, Slot::Intro26).is_some()
    }
}

fn section<'a>(
    xml: &'a str,
    group: Node<'_, '_>,
    series: &str,
    videos: &'a [TrackVideo],
    cameras: &MissingCameras,
    warnings: &mut Vec<String>,
) -> Result<(usize, Section<'a>)> {
    let spot = group
        .children()
        .find(|n| n.has_tag_name("ConditionGroup"))
        .ok_or_else(|| Error::Other(format!("{ECA}: {series} has no circuits")))?;
    let voice = if series == WORLD {
        "SessionIntro_F1W"
    } else {
        "SessionIntro"
    };
    let title = template(group, OPEN, "track_intro", Some(voice))?;
    let weather = template(group, WEATHER, "weather_intro", None)?;
    let map = template(group, MAP, "", Some("TrackIntro"))?;
    let (tag, slots): (_, &[_]) = match series {
        F2 => ("F2", &[(Slot::IntroF2, 0)]),
        WORLD => ("W", &[(Slot::Intro, 0)]),
        _ => ("F1", &[(Slot::Intro, 7), (Slot::Intro26, 8)]),
    };
    let mut tracks = BTreeMap::new();
    for v in videos.iter().filter(|v| wants(v, series)) {
        // IDs stay JSON keys. Only the track code and the launcher's generated, ASCII
        // game paths (never a user-supplied filename) appear in XML attributes.
        if v.code.is_empty()
            || !v
                .code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            warnings.push(format!("track {}: invalid broadcast code {:?}", v.id, v.code));
            continue;
        }
        let key = format!("SW_{tag}_{}", v.code);
        let absent = cameras.get(&v.code).map(Vec::as_slice).unwrap_or_default();
        let mut actions = shot(xml, title, &format!("{key}_Start"), None, absent)?;
        actions.push_str(&shot(xml, weather, &format!("{key}_Weather"), None, absent)?);
        for &(slot, season) in slots {
            let Some(file) = clip(v, slot) else { continue };
            let video = match shot(xml, map, &format!("{key}_Map_{season}"), Some(file), absent) {
                Ok(video) => video,
                Err(why) => {
                    let msg = format!("track {}: {} skipped in broadcast: {why}", v.id, file.named_by);
                    if !warnings.contains(&msg) {
                        warnings.push(msg);
                    }
                    continue;
                }
            };
            if season == 0 {
                actions.push_str(&video);
            } else {
                let year = season + 2018;
                actions.push_str(&format!(r#"<ConditionGroup name="{key}_{year}" numConditions="1" enabled="True"><Condition name=""><Operator type="Equal"/><Functor type="Function" name="seasonStatId"/><Functor type="Value" name="{year}" value="{season}"/></Condition>{video}</ConditionGroup>"#));
            }
        }
        tracks.insert(
            v.id.as_str(),
            Shots {
                code: &v.code,
                actions,
            },
        );
    }
    let occupied = group
        .descendants()
        .filter(|n| n.has_tag_name("Condition"))
        .filter(|n| {
            n.children()
                .any(|f| f.has_tag_name("Functor") && f.attribute("name") == Some("currentTrack"))
        })
        .filter_map(|n| {
            n.children()
                .find(|f| f.has_tag_name("Functor") && f.attribute("type") == Some("Value"))?
                .attribute("value")?
                .parse()
                .ok()
        })
        .collect();
    Ok((
        spot.range().start,
        Section {
            stock: "",
            occupied,
            tracks,
        },
    ))
}

fn plan<'a>(
    xml: &'a str,
    videos: &'a [TrackVideo],
    cameras: &MissingCameras,
    warnings: &mut Vec<String>,
) -> Result<Broadcast<'a>> {
    let doc = Document::parse(xml).map_err(|e| Error::Other(format!("{ECA}: {e}")))?;
    let mut race = doc.root_element();
    for (tag, name) in [
        ("Events", None),
        ("GameEvent", Some("onStartRace")),
        ("ConditionGroup", Some("Talking_Points")),
        ("ConditionGroup", Some("GenericRace")),
    ] {
        race = race
            .children()
            .find(|n| n.has_tag_name(tag) && n.attribute("name") == name)
            .ok_or_else(|| Error::Other(format!("{ECA}: missing race broadcast group {tag} {name:?}")))?;
    }
    let mut sections = Vec::new();
    let mut start = 0;
    for group in race.children().filter(|g| g.has_tag_name("ConditionGroup")) {
        let Some(series @ (F1 | F2 | WORLD)) = group.attribute("name") else {
            continue;
        };
        if !videos.iter().any(|v| wants(v, series)) {
            continue;
        }
        let (end, mut section) = section(xml, group, series, videos, cameras, warnings)?;
        section.stock = &xml[start..end];
        sections.push(section);
        start = end;
    }
    if sections.is_empty() {
        return Err(Error::Other(format!("{ECA}: no matching race broadcasts")));
    }
    Ok(Broadcast {
        version: 1,
        sections,
        tail: &xml[start..],
    })
}

pub(super) fn requested(videos: &[TrackVideo]) -> bool {
    videos.iter().any(|v| wants(v, F1) || wants(v, F2))
}

/// Only use a saved build when generation succeeded. A temporary read error
/// should leave the stock script in place and retry on the next launch.
pub(super) fn stage(game: &Path, tracks: &Tracks, built: &mut Built) -> Result<bool> {
    let videos = &tracks.videos;
    if !requested(videos) {
        return Ok(true);
    }
    if built.plan.loader.is_empty() {
        built
            .warnings
            .push("track broadcasts need the in-game loader".into());
        return Ok(true);
    }
    if built
        .plan
        .data
        .keys()
        .chain(built.plan.added.keys())
        .any(|p| p.eq_ignore_ascii_case(ECA))
        || built
            .plan
            .loader
            .keys()
            .any(|p| p.eq_ignore_ascii_case("swofty/overlay/game/eca.xml"))
    {
        built.warnings.push(format!(
            "another addon supplies {ECA}; leaving its race broadcasts in place"
        ));
        return Ok(true);
    }
    let source = built.overlay.join(PLAN);
    let mut write = || -> Result<usize> {
        let xml = stock(game)?;
        let cameras = cameras(tracks, built);
        let program = plan(&xml, videos, &cameras, &mut built.warnings)?;
        std::fs::create_dir_all(source.parent().expect("plan has a folder")).map_err(io_err(&source))?;
        crate::write_json(&source, &program)?;
        Ok(program.sections.len())
    };
    match write() {
        Ok(n) => {
            built.place_loader(PLAN.into(), source)?;
            built.lines.push(format!(
                "track broadcasts: {n} race intro group(s) for the core to bind at boot"
            ));
        }
        Err(e) => {
            built.warnings.push(format!("track broadcasts skipped: {e}"));
            return Ok(false);
        }
    }
    Ok(true)
}

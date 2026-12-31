use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use swofty_formats::erp::{Entry, Erp, ErpFile, Packer, Resource};
use swofty_formats::pkg::{Node, Obj, Pkg, Val, Value};

use super::place::{ASSET_ROOT, SLOT_DIR, slot_asset_group, slot_file};
use crate::content::track_package::TrackPackage;
use crate::erp::pack;
use crate::parallel::{readers, try_in_parallel};
use crate::{Error, Result, io_err};

pub const PICTURE_SLOT: &str = "invitational_image_2";
const UI: &str = "2025_asset_groups/ui_package";
const OVERRIDES: &str = "eaid://ui_package/databases/overrides.uidb";
const MINIMAP: &str = "eaid://ui_package/databases/minimap.uidb";
const UIDTA: &str = "eaid://ui_package/art/texture_arrays/ui_dynamic_texture_loading.uidta";
const ARRAY_LEVEL: i32 = 3;

pub const UI_ERPS: &[&str] = &[
    "databases.erp",
    "persistent.erp",
    "flow_race.erp",
    "common_front_end.erp",
    "flow_f1_world.erp",
    "flow_career_hub.erp",
    "flow_career_season_setup.erp",
    "flow_car_monitor.erp",
    "flow_frontend.erp",
    "screens/challenge_career_episode.erp",
];

pub const ARRAY_SLOTS: &[(&str, &str)] = &[
    ("tracks.flags_circle", "flag_circle"),
    ("tracks.flags_rectangle", "flag_rectangle"),
    ("tracks.flags_rectangle_small", "flag_rectangle_small"),
    ("fe_world.tracks", "preview_small"),
    ("fe_world.tracks_26", "preview_small"),
    ("fe_world.tracks_bg", "preview_background"),
    ("fe_world.tracks_26_bg", "preview_background"),
    ("fe_world.tracks_spline", "spline"),
    ("fe_world.tracks_spline_large", "spline_large"),
];

const DYNAMIC: &[(&str, &[&str])] = &[
    (
        "fe_world.track_select",
        &["preview_scene_1", "preview_scene_2", "preview_scene_3"],
    ),
    (
        "fe_world.track_select_26",
        &["preview_scene_1", "preview_scene_2", "preview_scene_3"],
    ),
    (
        "fe_world.track_select_f2",
        &["preview_scene_1", "preview_scene_2", "preview_scene_3"],
    ),
    (
        "fe_world.track_select_26_f2",
        &["preview_scene_1", "preview_scene_2", "preview_scene_3"],
    ),
    ("session_manager.track_images", &["session_image"]),
    ("session_manager.track_images_26", &["session_image"]),
];

fn ui_file(rel: &str) -> String {
    format!("{UI}/{rel}")
}

fn texarray(list: &str) -> String {
    format!("eaid://ui_package/art/texture_arrays/overrides.uidb/overrides.{list}.texarray")
}

fn shared_picture(code: &str, key: &str) -> String {
    format!("eaid://ui_package/art/textures/track_installer/shared/{code}/{key}.tif")
}

pub struct MapUi<'a> {
    pub pkg: &'a TrackPackage,
    pub dir: &'a Path,
    pub asset_group: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiBuild {
    pub dir: PathBuf,
    pub replaced: BTreeMap<String, PathBuf>,
    pub lists: BTreeMap<String, BTreeSet<String>>,
    pub kept: Kept,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Surface {
    format: u32,
    width: u32,
    height: u32,
    mips: u32,
    slices: u32,
}

fn u32_at(d: &[u8], at: usize) -> Result<u32> {
    d.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
        .ok_or_else(|| Error::Map("surface header is too short".into()))
}

fn put_u32(d: &mut [u8], at: usize, v: u32) {
    d[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn surface(head: &[u8]) -> Result<Surface> {
    Ok(Surface {
        format: u32_at(head, 8)?,
        width: u32_at(head, 12)?,
        height: u32_at(head, 16)?,
        mips: u32_at(head, 24)?,
        slices: u32_at(head, 28)?,
    })
}

struct Map<'a> {
    ui: &'a MapUi<'a>,
    images: BTreeMap<String, String>,
    minimap: Option<serde_json::Value>,
    res: HashMap<String, Resource>,
}

impl MapUi<'_> {
    fn json(&self, rel: Option<&String>) -> Result<Option<serde_json::Value>> {
        match rel {
            Some(rel) => crate::read_json(&self.dir.join(rel)).map(Some),
            None => Ok(None),
        }
    }

    /// The names of the map's pictures in its archive, by what each is for.
    fn images(&self) -> Result<BTreeMap<String, String>> {
        Ok(self
            .json(self.pkg.ui.as_ref().and_then(|u| u.images_file.as_ref()))?
            .and_then(|v| v.get("resources").cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    fn minimap(&self) -> Result<Option<serde_json::Value>> {
        self.json(self.pkg.ui.as_ref().and_then(|u| u.minimap_file.as_ref()))
    }

    fn lacks(&self, eaid: &str) -> Error {
        Error::Map(format!(
            "{}: images.json names {eaid}, which the archive lacks",
            self.pkg.track_code
        ))
    }

    /// The headers of the map's pictures for [`ARRAY_SLOTS`], by what each is for. The pictures themselves, tens of
    /// megabytes of a map, stay unread.
    fn heads(&self) -> Result<BTreeMap<&'static str, Vec<u8>>> {
        let images = self.images()?;
        let path = self.dir.join(&self.pkg.erp);
        let archive = ErpFile::open(&path)?;
        let mut file = std::fs::File::open(&path).map_err(io_err(&path))?;
        let mut heads = BTreeMap::new();
        for (_, key) in ARRAY_SLOTS {
            let Some(eaid) = images.get(*key).filter(|_| !heads.contains_key(key)) else {
                continue;
            };
            let named = |name: &str| archive.erp.resources.iter().rfind(|r| r.name == name);
            let (Some(_), Some(surf)) = (named(eaid), named(&format!("{eaid}.image"))) else {
                return Err(self.lacks(eaid));
            };
            heads.insert(*key, archive.fragment_data(&mut file, surf, 0)?);
        }
        Ok(heads)
    }
}

impl<'a> Map<'a> {
    fn load(ui: &'a MapUi<'a>) -> Result<Self> {
        let images = ui.images()?;
        let minimap = ui.minimap()?;
        let want: BTreeSet<String> = images
            .values()
            .flat_map(|e| [e.clone(), format!("{e}.image")])
            .collect();
        let res = Erp::read_matching(&ui.dir.join(&ui.pkg.erp), |n| want.contains(n))?
            .into_iter()
            .map(|r| (r.name.clone(), r))
            .collect();
        Ok(Self {
            ui,
            images,
            minimap,
            res,
        })
    }

    fn code(&self) -> &str {
        &self.ui.pkg.track_code
    }

    fn image(&self, key: &str) -> Result<Option<(&Resource, &Resource)>> {
        let Some(eaid) = self.images.get(key) else {
            return Ok(None);
        };
        let view = self.res.get(eaid);
        let surf = self.res.get(&format!("{eaid}.image"));
        match (view, surf) {
            (Some(v), Some(s)) => Ok(Some((v, s))),
            _ => Err(self.ui.lacks(eaid)),
        }
    }
}

fn obj_at<'n>(node: &'n mut Node, path: &[&str]) -> Result<&'n mut Node> {
    let mut cur = node;
    for p in path {
        cur = cur
            .as_obj_mut()
            .and_then(|o| o.get_mut(p))
            .ok_or_else(|| Error::Map(format!("UI database has no {}", path.join("."))))?;
    }
    Ok(cur)
}

fn name_of(n: &Node) -> Option<&str> {
    n.as_obj()?.get("Name")?.as_val()?.as_str()
}

fn set_str(node: &mut Node, key: &str, value: &str) -> Result<()> {
    let o = node
        .as_obj_mut()
        .ok_or_else(|| Error::Map(format!("UI entry is not an object at {key}")))?;
    match o.get_mut(key).and_then(Node::as_val_mut) {
        Some(v) if v.as_str().is_some() => v.set_str(value),
        Some(_) => return Err(Error::Map(format!("UI entry {key} is not a string"))),
        None => o.set(key, Node::Val(Val::str(value))),
    }
    Ok(())
}

fn set_value_str(entry: &mut Node, field: &str, value: &str) -> Result<()> {
    let f = obj_at(entry, &["Contents", field])?;
    set_str(f, "Value", value)
}

fn set_f32(node: &mut Node, value: f32) -> Result<()> {
    let v = node
        .as_obj_mut()
        .and_then(|o| o.get_mut("Value"))
        .and_then(Node::as_val_mut)
        .ok_or_else(|| Error::Map("UI value is missing".into()))?;
    v.value = Value::Raw(value.to_le_bytes().to_vec());
    Ok(())
}

fn upsert(items: &mut Vec<Node>, name: &str, entry: Node) -> usize {
    match items.iter().position(|n| name_of(n) == Some(name)) {
        Some(i) => {
            items[i] = entry;
            i
        }
        None => {
            items.push(entry);
            items.len() - 1
        }
    }
}

fn put_slice(data: &mut Vec<u8>, slices: &mut u32, index: usize, pixels: &[u8], blank: Option<usize>) {
    let size = pixels.len();
    let count = *slices as usize;
    if index > count {
        let fill = blank
            .filter(|b| *b < count)
            .and_then(|b| data.get(b * size..(b + 1) * size))
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| vec![0; size]);
        for _ in count..index {
            data.extend_from_slice(&fill);
        }
        *slices = index as u32;
    }
    if index < *slices as usize {
        data[index * size..(index + 1) * size].copy_from_slice(pixels);
    } else {
        data.extend_from_slice(pixels);
        *slices += 1;
    }
}

fn edit_pkg(packer: &Packer, res: &mut Resource, edit: impl FnOnce(&mut Pkg) -> Result<()>) -> Result<()> {
    let mut pkg = Pkg::parse(&res.fragments[0].data()?)?;
    edit(&mut pkg)?;
    pack::set_fragment_at(packer, res, 0, &pkg.to_bytes()?, 19)
}

fn f(v: &serde_json::Value) -> Result<f32> {
    v.as_f64()
        .map(|x| x as f32)
        .ok_or_else(|| Error::Map(format!("minimap.json: {v} is not a number")))
}

fn minimap_entry(
    template: &Node,
    code: &str,
    index: usize,
    asset_group: &str,
    mm: &serde_json::Value,
) -> Result<Node> {
    let mut e = template.clone();
    set_str(&mut e, "Name", code)?;
    for (key, default) in [
        ("rotation", 0.0),
        ("padding", 0.0),
        ("zoom_factor", 1.0),
        ("dimensions", 1024.0),
    ] {
        if let Ok(node) = obj_at(&mut e, &["Contents", key]) {
            set_f32(node, mm.get(key).map(f).transpose()?.unwrap_or(default))?;
        }
    }
    set_value_str(&mut e, "asset_group", asset_group)?;
    set_value_str(
        &mut e,
        "current_texture_dict",
        &format!("hud.minimap.tracks[{index}].textures"),
    )?;
    for dict in ["textures", "textures_om_xm"] {
        let Some(src) = mm.get(dict) else { continue };
        for (corner, xy) in src
            .get("corners")
            .and_then(|c| c.as_object())
            .into_iter()
            .flatten()
        {
            let arr = obj_at(&mut e, &["Contents", dict, "Contents", corner, "Contents"])?
                .as_arr_mut()
                .ok_or_else(|| Error::Map(format!("minimap {dict}.{corner} is not a list")))?;
            for (i, node) in arr.items.iter_mut().take(2).enumerate() {
                set_f32(node, f(&xy[i])?)?;
            }
        }
        for (key, id) in src
            .get("resources")
            .and_then(|c| c.as_object())
            .into_iter()
            .flatten()
        {
            let id = id.as_str().unwrap_or_default();
            let node = obj_at(&mut e, &["Contents", dict, "Contents", key])?;
            set_str(node, "Value", id.strip_prefix("eaid://").unwrap_or(id))?;
        }
    }
    Ok(e)
}

fn patch_minimap(packer: &Packer, res: &mut Resource, maps: &[Map]) -> Result<()> {
    edit_pkg(packer, res, |pkg| {
        let list = obj_at(
            &mut pkg.root,
            &["hud", "Contents", "minimap", "Contents", "tracks", "Contents"],
        )?
        .as_arr_mut()
        .ok_or_else(|| Error::Map("minimap tracks is not a list".into()))?;
        let template = list
            .items
            .iter()
            .find(|n| {
                n.as_obj()
                    .and_then(|o| o.get("Contents"))
                    .and_then(Node::as_obj)
                    .and_then(|c| c.get("dimensions"))
                    .is_some()
            })
            .or_else(|| list.items.first())
            .cloned()
            .ok_or_else(|| Error::Map("minimap has no tracks".into()))?;
        for m in maps {
            let Some(mm) = &m.minimap else { continue };
            let index = list
                .items
                .iter()
                .position(|n| name_of(n) == Some(m.code()))
                .unwrap_or(list.items.len());
            let entry = minimap_entry(&template, m.code(), index, &m.ui.asset_group, mm)?;
            upsert(&mut list.items, m.code(), entry);
        }
        Ok(())
    })
}

fn rewrite(original: &Path, dst: &Path, mut replace: HashMap<String, Resource>) -> Result<()> {
    let file = ErpFile::open(original)?;
    let entries = file
        .erp
        .resources
        .iter()
        .map(|r| match replace.remove(&r.name) {
            Some(new) => Entry::Owned(new),
            None => Entry::Copy(r),
        })
        .collect();
    if let Some(name) = replace.keys().next() {
        return Err(Error::Map(format!("{} has no {name}", original.display())));
    }
    let dir = dst.parent().expect("has parent");
    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    file.write(entries, dst)?;
    Ok(())
}

fn load_one(path: &Path, name: &str) -> Result<Resource> {
    Erp::read_matching(path, |n| n == name)?
        .pop()
        .ok_or_else(|| Error::Map(format!("{} has no {name}", path.display())))
}

pub fn stamp(maps: &[MapUi], original: &dyn Fn(&str) -> PathBuf) -> Result<String> {
    let mut h = <sha2::Sha256 as sha2::Digest>::new();
    for m in maps {
        sha2::Digest::update(&mut h, serde_json::to_vec(m.pkg).expect("serialisable"));
        sha2::Digest::update(&mut h, &m.asset_group);
        for rel in [
            m.pkg.ui.as_ref().and_then(|u| u.images_file.clone()),
            m.pkg.ui.as_ref().and_then(|u| u.minimap_file.clone()),
        ]
        .into_iter()
        .flatten()
        {
            let p = m.dir.join(rel);
            sha2::Digest::update(&mut h, std::fs::read(&p).map_err(io_err(&p))?);
        }
        let erp = m.dir.join(&m.pkg.erp);
        let meta = std::fs::metadata(&erp).map_err(io_err(&erp))?;
        sha2::Digest::update(&mut h, format!("{}|{:?}", meta.len(), meta.modified().ok()));
    }
    for rel in UI_ERPS
        .iter()
        .map(|r| ui_file(r))
        .chain([slot_file(PICTURE_SLOT)])
    {
        let p = original(&rel);
        let meta = std::fs::metadata(&p).map_err(io_err(&p))?;
        sha2::Digest::update(&mut h, format!("{rel}|{}|{:?}", meta.len(), meta.modified().ok()));
    }
    Ok(crate::game_folder::baseline::hex(&sha2::Digest::finalize(h))[..16].to_owned())
}

fn entry_complete(out: &Path, done: &Path, targets: &[String]) -> bool {
    done.is_file()
        && targets.iter().all(|rel| {
            let target = out.join(rel);
            target.is_file() && crate::durable::damaged(&target).is_none()
        })
}

pub type Lists = BTreeMap<String, BTreeSet<String>>;

pub type Kept = BTreeMap<(String, String), BTreeSet<String>>;

fn kept(maps: &[MapUi], lists: &Lists, array_erps: &BTreeMap<String, Vec<&str>>) -> Kept {
    let mut kept = Kept::new();
    let pictured: BTreeSet<String> = lists
        .iter()
        .filter(|(_, s)| !s.is_empty())
        .map(|(c, _)| c.clone())
        .collect();
    if !pictured.is_empty() {
        kept.insert((ui_file("databases.erp"), OVERRIDES.into()), pictured);
    }
    let mapped: BTreeSet<String> = maps
        .iter()
        .filter(|m| m.pkg.ui.as_ref().is_some_and(|u| u.minimap_file.is_some()))
        .map(|m| m.pkg.track_code.clone())
        .collect();
    if !mapped.is_empty() {
        for rel in ["databases.erp", "flow_race.erp"] {
            kept.insert((ui_file(rel), MINIMAP.into()), mapped.clone());
        }
    }
    for (rel, ls) in array_erps {
        for list in ls {
            let codes: BTreeSet<String> = lists
                .iter()
                .filter(|(_, s)| s.contains(*list))
                .map(|(c, _)| c.clone())
                .collect();
            for name in [texarray(list), format!("{}.image", texarray(list))] {
                kept.insert((rel.clone(), name), codes.clone());
            }
        }
    }
    kept
}

fn misfit(s: &Surface, t: &Surface, list: &str) -> Option<String> {
    if s.format != t.format {
        return Some(format!(
            "has format {:#x}, {list} wants {:#x}",
            s.format, t.format
        ));
    }
    if (s.width, s.height) != (t.width, t.height) {
        return Some(format!(
            "is {}x{}, {list} wants {}x{}",
            s.width, s.height, t.width, t.height
        ));
    }
    if s.mips != t.mips {
        return Some(format!("has {} mips, {list} wants {}", s.mips, t.mips));
    }
    None
}

/// The headers of the game's texture arrays of [`ARRAY_SLOTS`], by list, from the first of the menu archives that has
/// each.
fn stock_surfaces(original: &dyn Fn(&str) -> PathBuf) -> Result<HashMap<&'static str, Surface>> {
    let mut stock = HashMap::new();
    for rel in UI_ERPS {
        if stock.len() == ARRAY_SLOTS.len() {
            break;
        }
        let p = original(&ui_file(rel));
        let archive = ErpFile::open(&p)?;
        let mut file = std::fs::File::open(&p).map_err(io_err(&p))?;
        for (list, _) in ARRAY_SLOTS {
            let name = format!("{}.image", texarray(list));
            let Some(r) = archive.erp.resources.iter().rfind(|r| r.name == name) else {
                continue;
            };
            if !stock.contains_key(list) {
                let s = surface(&archive.fragment_data(&mut file, r, 0)?)
                    .map_err(|e| Error::Map(format!("{}: {name}: {e}", p.display())))?;
                stock.insert(*list, s);
            }
        }
    }
    Ok(stock)
}

/// The lists the pictures of each of `maps` fit in, by track code, and what was left out of them. Builds ask more
/// than once, so it reads no more of the archives than the pictures' headers.
pub fn plan_lists(maps: &[MapUi], original: &dyn Fn(&str) -> PathBuf) -> Result<(Lists, Vec<String>)> {
    let mut lists = BTreeMap::new();
    let mut notes = Vec::new();
    let stock = stock_surfaces(original)?;
    let threads = readers(maps.iter().map(|m| m.dir));
    for (m, heads) in maps.iter().zip(try_in_parallel(maps, threads, MapUi::heads)?) {
        let code = &m.pkg.track_code;
        let mut set = BTreeSet::new();
        for (list, key) in ARRAY_SLOTS {
            let Some(head) = heads.get(key) else { continue };
            let s = match surface(head) {
                Ok(s) => s,
                Err(e) => {
                    notes.push(format!("{code}: {key} can't be read ({e}); left out"));
                    continue;
                }
            };
            let Some(t) = stock.get(list) else {
                notes.push(format!("{code}: the game has no {list} texture array"));
                continue;
            };
            match misfit(&s, t, list) {
                None => {
                    set.insert((*list).to_owned());
                }
                Some(why) => notes.push(format!("{code}: {key} {why}; left out")),
            }
        }
        lists.insert(code.clone(), set);
    }
    Ok((lists, notes))
}

/// The map UI's archives for `maps`, compressed by `packer`. The texture arrays' surfaces are compressed
/// together once every array is filled, one batch per level.
pub fn build_ui(
    maps: &[MapUi],
    original: &dyn Fn(&str) -> PathBuf,
    cache: &Path,
    packer: &Packer,
) -> Result<UiBuild> {
    let out = cache.join(stamp(maps, original)?);
    let (lists, notes) = plan_lists(maps, original)?;
    let mut build = UiBuild {
        dir: out.clone(),
        lists: lists.clone(),
        notes,
        ..UiBuild::default()
    };
    let mut targets: Vec<String> = [
        ui_file("databases.erp"),
        ui_file("flow_race.erp"),
        ui_file("persistent.erp"),
        slot_file(PICTURE_SLOT),
    ]
    .into();
    let mut array_erps: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (list, _) in ARRAY_SLOTS {
        if !lists.values().any(|s| s.contains(*list)) {
            continue;
        }
        let name = format!("{}.image", texarray(list));
        for rel in UI_ERPS {
            let p = original(&ui_file(rel));
            if ErpFile::open(&p)?.erp.resources.iter().any(|r| r.name == name) {
                array_erps.entry(ui_file(rel)).or_default().push(list);
            }
        }
    }
    build.kept = kept(maps, &lists, &array_erps);
    targets.extend(array_erps.keys().cloned());
    targets.sort();
    targets.dedup();
    let done = out.join(".done");
    let pads = if entry_complete(&out, &done, &targets) {
        std::fs::read_to_string(&done).map_err(io_err(&done))?
    } else {
        std::fs::remove_file(&done).ok();
        let loaded: Vec<Map> = maps.iter().map(Map::load).collect::<Result<_>>()?;
        let mut edits: BTreeMap<String, HashMap<String, Resource>> = BTreeMap::new();

        let mut overrides = load_one(&original(&ui_file("databases.erp")), OVERRIDES)?;
        let mut order: BTreeMap<&str, Vec<(usize, &Map)>> = BTreeMap::new();
        let mut listed: BTreeMap<&str, (usize, Option<usize>)> = BTreeMap::new();
        edit_pkg(packer, &mut overrides, |pkg| {
            for m in &loaded {
                for (list, key) in ARRAY_SLOTS {
                    if !lists[m.code()].contains(*list) {
                        continue;
                    }
                    let (a, b) = list.split_once('.').expect("dotted");
                    let items = &mut obj_at(
                        &mut pkg.root,
                        &["overrides", "Contents", a, "Contents", b, "Contents"],
                    )?
                    .as_arr_mut()
                    .ok_or_else(|| Error::Map(format!("overrides {list} is not a list")))?
                    .items;
                    listed.entry(list).or_insert_with(|| {
                        (
                            items.len(),
                            items.iter().position(|n| name_of(n) == Some("blank")),
                        )
                    });
                    let mut entry = items
                        .first()
                        .cloned()
                        .ok_or_else(|| Error::Map(format!("overrides {list} is empty")))?;
                    set_str(&mut entry, "Name", m.code())?;
                    let eaid = &m.images[*key];
                    set_str(&mut entry, "Value", eaid.strip_prefix("eaid://").unwrap_or(eaid))?;
                    let index = upsert(items, m.code(), entry);
                    order.entry(list).or_default().push((index, m));
                }
            }
            Ok(())
        })?;
        edits
            .entry(ui_file("databases.erp"))
            .or_default()
            .insert(OVERRIDES.into(), overrides);
        for rel in ["databases.erp", "flow_race.erp"] {
            let mut mm = load_one(&original(&ui_file(rel)), MINIMAP)?;
            patch_minimap(packer, &mut mm, &loaded)?;
            edits.entry(ui_file(rel)).or_default().insert(MINIMAP.into(), mm);
        }

        let mut arrays: HashMap<&str, (Resource, Resource)> = HashMap::new();
        let mut pads = Vec::new();
        let deferred = packer.clone().deferring(true);
        for (rel, ls) in &array_erps {
            for list in ls {
                if !arrays.contains_key(list) {
                    let p = original(rel);
                    let mut surf = load_one(&p, &format!("{}.image", texarray(list)))?;
                    let mut view = load_one(&p, &texarray(list))?;
                    let mut head = surf.fragments[0].data()?;
                    let mut data = surf.fragments[1].data()?;
                    let mut slices = surface(&head)?.slices;
                    let size = data.len() / slices.max(1) as usize;
                    let (entries, blank) = listed[*list];
                    let had = slices as usize;
                    for (index, m) in &order[*list] {
                        let key = ARRAY_SLOTS.iter().find(|(l, _)| l == list).expect("known").1;
                        let (_, img) = m.image(key)?.expect("planned");
                        let pixels = img.fragments[1].data()?;
                        if pixels.len() != size {
                            return Err(Error::Map(format!(
                                "{}: {key} is {} bytes, a {list} slice is {size}",
                                m.code(),
                                pixels.len()
                            )));
                        }
                        put_slice(&mut data, &mut slices, *index, &pixels, blank);
                    }
                    let blanks = (had..slices as usize)
                        .filter(|i| !order[*list].iter().any(|(at, _)| at == i))
                        .count();
                    if blanks > 0 {
                        pads.push(format!(
                            "{list}: the game's list has {entries} entries but only {had} pictures; \
                             {blanks} blank picture(s) fill the gap. Repair the game files if a menu shows \
                             the wrong picture"
                        ));
                    }
                    put_u32(&mut head, 28, slices);
                    pack::set_fragment_at(&deferred, &mut surf, 0, &head, 19)?;
                    pack::set_fragment_at(&deferred, &mut surf, 1, &data, ARRAY_LEVEL)?;
                    let mut v = view.fragments[0].data()?;
                    put_u32(&mut v, 0x14, slices);
                    pack::set_fragment_at(&deferred, &mut view, 0, &v, 19)?;
                    arrays.insert(list, (surf, view));
                }
            }
        }
        pack::settle(packer, arrays.values_mut().flat_map(|(surf, view)| [surf, view]))?;
        for (rel, ls) in &array_erps {
            for list in ls {
                let (surf, view) = &arrays[list];
                let e = edits.entry(rel.clone()).or_default();
                e.insert(surf.name.clone(), surf.clone());
                e.insert(view.name.clone(), view.clone());
            }
        }

        let pers = original(&ui_file("persistent.erp"));
        let mut uidta = load_one(&pers, UIDTA)?;
        let mut pictures = Vec::new();
        edit_pkg(packer, &mut uidta, |pkg| {
            let groups = pkg
                .root
                .as_obj_mut()
                .and_then(|o| o.get_mut("TextureArrays"))
                .and_then(Node::as_arr_mut)
                .ok_or_else(|| Error::Map("the dynamic texture list is missing".into()))?;
            for m in &loaded {
                let mut copied = BTreeSet::new();
                for (group, keys) in DYNAMIC {
                    let Some(g) = groups.items.iter_mut().find(|g| name_of(g) == Some(group)) else {
                        continue;
                    };
                    let entries = &mut g
                        .as_obj_mut()
                        .and_then(|o| o.get_mut("TextureArray"))
                        .and_then(Node::as_arr_mut)
                        .ok_or_else(|| Error::Map(format!("{group} has no textures")))?
                        .items;
                    for (n, key) in keys.iter().enumerate() {
                        if m.image(key)?.is_none() {
                            continue;
                        }
                        let name = if n == 0 {
                            m.code().to_owned()
                        } else {
                            format!("{}_{}", m.code(), n + 1)
                        };
                        let rid = shared_picture(m.code(), key);
                        let mut entry = entries
                            .first()
                            .cloned()
                            .unwrap_or_else(|| Node::Obj(Obj::new(Vec::new())));
                        set_str(&mut entry, "Name", &name)?;
                        set_str(&mut entry, "AssetGroupPath", &slot_asset_group(PICTURE_SLOT))?;
                        set_str(&mut entry, "ResourceId", &rid)?;
                        upsert(entries, &name, entry);
                        if copied.insert(*key) {
                            let (view, surf) = m.image(key)?.expect("checked");
                            let mut s = surf.clone();
                            s.name = format!("{rid}.image");
                            let mut v = view.clone();
                            let data = v.fragments[0].data()?;
                            let mut head = data
                                .get(..24)
                                .ok_or_else(|| Error::Map("short view".into()))?
                                .to_vec();
                            head.extend_from_slice(s.name.as_bytes());
                            head.push(0);
                            pack::set_fragment_at(packer, &mut v, 0, &head, 19)?;
                            v.name = rid.clone();
                            pictures.push(s);
                            pictures.push(v);
                        }
                    }
                }
            }
            Ok(())
        })?;
        edits
            .entry(ui_file("persistent.erp"))
            .or_default()
            .insert(UIDTA.into(), uidta);

        for (rel, replace) in edits {
            rewrite(&original(&rel), &out.join(&rel), replace)?;
        }
        let slot_in = original(&slot_file(PICTURE_SLOT));
        let file = ErpFile::open(&slot_in)?;
        let names: BTreeSet<&str> = pictures.iter().map(|r| r.name.as_str()).collect();
        let mut entries: Vec<Entry> = file
            .erp
            .resources
            .iter()
            .filter(|r| !names.contains(r.name.as_str()))
            .map(Entry::Copy)
            .collect();
        entries.extend(pictures.into_iter().map(Entry::Owned));
        let dst = out.join(slot_file(PICTURE_SLOT));
        let dir = dst.parent().expect("has parent");
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        file.write(entries, &dst)?;
        let pads = pads.join("\n");
        crate::durable::mark(&out, &done, pads.as_bytes());
        pads
    };
    build.notes.extend(pads.lines().map(str::to_owned));
    for rel in targets {
        build.replaced.insert(rel.clone(), out.join(&rel));
    }
    let _ = (ASSET_ROOT, SLOT_DIR);
    Ok(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menus_entry_missing_a_target_is_not_complete() {
        let out = std::env::temp_dir().join(format!("swofty-menus-entry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let done = out.join(".done");
        let targets = vec![ui_file("databases.erp"), ui_file("flow_car_monitor.erp")];
        std::fs::create_dir_all(out.join(ui_file("databases.erp")).parent().unwrap()).unwrap();
        std::fs::write(out.join(ui_file("databases.erp")), b"x").unwrap();
        std::fs::write(&done, b"").unwrap();
        assert!(!entry_complete(&out, &done, &targets));
        std::fs::write(out.join(ui_file("flow_car_monitor.erp")), b"x").unwrap();
        assert!(entry_complete(&out, &done, &targets));
        std::fs::write(out.join(ui_file("databases.erp")), [0; 64]).unwrap();
        assert!(!entry_complete(&out, &done, &targets), "a zeroed target");
        std::fs::write(out.join(ui_file("databases.erp")), b"x").unwrap();
        std::fs::remove_file(&done).unwrap();
        assert!(!entry_complete(&out, &done, &targets));
        let _ = std::fs::remove_dir_all(&out);
    }

    fn array(slices: u8, size: usize) -> Vec<u8> {
        (0..slices).flat_map(|i| vec![i; size]).collect()
    }

    fn slice(data: &[u8], index: usize, size: usize) -> &[u8] {
        &data[index * size..(index + 1) * size]
    }

    #[test]
    fn stock_arrays_overwrite_and_append_in_place() {
        let mut data = array(32, 4);
        let mut slices = 32;
        put_slice(&mut data, &mut slices, 15, &[0xaa; 4], Some(2));
        put_slice(&mut data, &mut slices, 32, &[0xbb; 4], Some(2));
        put_slice(&mut data, &mut slices, 33, &[0xcc; 4], Some(2));
        assert_eq!(slices, 34);
        assert_eq!(data.len(), 34 * 4);
        assert_eq!(slice(&data, 14, 4), [14; 4]);
        assert_eq!(slice(&data, 15, 4), [0xaa; 4]);
        assert_eq!(slice(&data, 32, 4), [0xbb; 4]);
        assert_eq!(slice(&data, 33, 4), [0xcc; 4]);
    }

    #[test]
    fn a_list_longer_than_its_array_pads_with_the_blank_picture() {
        let mut data = array(34, 4);
        let mut slices = 34;
        put_slice(&mut data, &mut slices, 15, &[0xdd; 4], Some(2));
        put_slice(&mut data, &mut slices, 35, &[0xaa; 4], Some(2));
        put_slice(&mut data, &mut slices, 36, &[0xbb; 4], Some(2));
        assert_eq!(slices, 37);
        assert_eq!(data.len(), 37 * 4);
        assert_eq!(slice(&data, 15, 4), [0xdd; 4]);
        assert_eq!(slice(&data, 33, 4), [33; 4]);
        assert_eq!(slice(&data, 34, 4), [2; 4]);
        assert_eq!(slice(&data, 35, 4), [0xaa; 4]);
        assert_eq!(slice(&data, 36, 4), [0xbb; 4]);
        put_slice(&mut data, &mut slices, 34, &[0xcc; 4], Some(2));
        assert_eq!(slices, 37);
        assert_eq!(slice(&data, 34, 4), [0xcc; 4]);
    }

    #[test]
    fn padding_without_a_blank_entry_is_zeroed() {
        let mut data = array(4, 2);
        let mut slices = 4;
        put_slice(&mut data, &mut slices, 7, &[9; 2], None);
        assert_eq!(slices, 8);
        assert_eq!(&data[8..], [0, 0, 0, 0, 0, 0, 9, 9]);
        let mut data = array(4, 2);
        let mut slices = 4;
        put_slice(&mut data, &mut slices, 6, &[9; 2], Some(10));
        assert_eq!(&data[8..], [0, 0, 0, 0, 9, 9]);
    }

    fn head(format: u32, width: u32, height: u32, mips: u32, extra: u32) -> Vec<u8> {
        let mut h = vec![0u8; 40];
        for (at, v) in [
            (8, format),
            (12, width),
            (16, height),
            (24, mips),
            (28, 1),
            (36, extra),
        ] {
            put_u32(&mut h, at, v);
        }
        h
    }

    fn fit(add: &[u8], stock: &[u8], list: &str) -> Option<String> {
        misfit(&surface(add).unwrap(), &surface(stock).unwrap(), list)
    }

    #[test]
    fn a_flag_fits_a_stock_array_whose_header_carries_an_extra_word() {
        let stock = head(0x46, 100, 64, 1, 8);
        let addon = head(0x46, 100, 64, 1, 0);
        assert_eq!(fit(&addon, &stock, "tracks.flags_rectangle"), None);
    }

    #[test]
    fn a_misfit_names_the_field_and_the_wanted_value() {
        let list = "tracks.flags_rectangle";
        let stock = head(0x46, 100, 64, 1, 8);
        assert_eq!(
            fit(&head(0x46, 100, 64, 7, 0), &stock, list).unwrap(),
            "has 7 mips, tracks.flags_rectangle wants 1"
        );
        assert_eq!(
            fit(&head(0x46, 50, 64, 1, 0), &stock, list).unwrap(),
            "is 50x64, tracks.flags_rectangle wants 100x64"
        );
        assert_eq!(
            fit(&head(0x45, 100, 64, 1, 0), &stock, list).unwrap(),
            "has format 0x45, tracks.flags_rectangle wants 0x46"
        );
    }

    fn picture(name: &str, head: Vec<u8>, pixels: usize) -> [Resource; 2] {
        use swofty_formats::erp::{Fragment, STORED};
        let part = |data: Vec<u8>| Fragment::new(*b"temp", data.len() as u64, 0x10, STORED, data);
        let of = |name: String, kind: &str, fragments| Resource {
            name,
            kind: swofty_formats::erp::kind(kind).unwrap(),
            unk: vec![0; 4],
            fragments,
            hash: [0; 16],
        };
        [
            of(name.into(), "GfxSRVResource", vec![part(vec![0; 24])]),
            of(
                format!("{name}.image"),
                "GfxSurfaceRes",
                vec![part(head), part(vec![7; pixels])],
            ),
        ]
    }

    fn archive(resources: Vec<Resource>) -> Vec<u8> {
        use swofty_formats::erp::{HEADER_LEN, MAGIC};
        let mut header = [0u8; HEADER_LEN];
        header[..4].copy_from_slice(MAGIC);
        header[4..8].copy_from_slice(&3u32.to_le_bytes());
        Erp {
            header,
            version: 3,
            resources,
        }
        .to_bytes()
        .unwrap()
    }

    #[test]
    fn planning_reads_the_headers_of_the_pictures_and_not_the_pictures() {
        let dir = std::env::temp_dir().join(format!("swofty-menus-plan-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("screens")).unwrap();
        let (flag, small) = (head(0x46, 28, 28, 1, 0), head(0x46, 64, 32, 1, 0));
        for rel in UI_ERPS {
            let resources = match *rel {
                "common_front_end.erp" => vec![
                    picture(&texarray("tracks.flags_circle"), flag.clone(), 4),
                    picture(&texarray("fe_world.tracks"), small.clone(), 4),
                    picture(&texarray("fe_world.tracks_26"), flag.clone(), 4),
                ],
                // A later archive's array of the same name isn't the one the pictures are fitted to.
                "flow_career_hub.erp" => {
                    vec![picture(&texarray("tracks.flags_circle"), small.clone(), 4)]
                }
                _ => Vec::new(),
            };
            std::fs::write(dir.join(rel), archive(resources.into_iter().flatten().collect())).unwrap();
        }
        let names = serde_json::json!({ "resources": {
            "flag_circle": "eaid://a/flag.tif",
            "preview_small": "eaid://a/small.tif",
            "spline": "eaid://a/spline.tif",
        } });
        std::fs::write(dir.join("images.json"), names.to_string()).unwrap();
        let pkg: TrackPackage = serde_json::from_value(serde_json::json!({
            "track_code": "ring",
            "track_name": "Ring",
            "erp": "ring.erp",
            "activation": { "copy_from_track": "imola", "copy_slot": "bahrain" },
            "ui": { "images_file": "images.json" },
        }))
        .unwrap();
        let maps = [MapUi {
            pkg: &pkg,
            dir: &dir,
            asset_group: String::new(),
        }];
        let original = |rel: &str| dir.join(rel.strip_prefix(UI).unwrap().trim_start_matches('/'));
        let pictures = |last: &str| {
            [
                picture("eaid://a/flag.tif", flag.clone(), 4),
                picture("eaid://a/small.tif", small.clone(), 4),
                picture(last, flag.clone(), 4096),
            ]
            .concat()
        };
        let mut bytes = archive(pictures("eaid://a/spline.tif"));
        bytes.truncate(bytes.len() - 2048);
        std::fs::write(dir.join("ring.erp"), &bytes).unwrap();
        assert!(Map::load(&maps[0]).is_err(), "the last picture is cut off");
        let (lists, notes) = plan_lists(&maps, &original).unwrap();
        assert_eq!(
            lists["ring"].iter().collect::<Vec<_>>(),
            ["fe_world.tracks", "tracks.flags_circle"]
        );
        assert_eq!(
            notes,
            [
                "ring: preview_small is 64x32, fe_world.tracks_26 wants 28x28; left out",
                "ring: the game has no fe_world.tracks_spline texture array",
            ]
        );
        std::fs::write(dir.join("ring.erp"), archive(pictures("eaid://a/other.tif"))).unwrap();
        assert_eq!(
            plan_lists(&maps, &original).unwrap_err().to_string(),
            Map::load(&maps[0])
                .unwrap()
                .image("spline")
                .unwrap_err()
                .to_string()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
    fn a_standard_flag_fits_every_stock_flag_array() {
        let data = PathBuf::from(std::env::var_os("SWOFTY_STOCK_DATA").expect("set"));
        let baseline = std::fs::read_dir(data.join("baseline"))
            .unwrap()
            .flatten()
            .map(|e| e.path().join("baseline.json"))
            .find(|p| p.is_file())
            .unwrap();
        let b: crate::game_folder::baseline::Baseline =
            serde_json::from_slice(&std::fs::read(baseline).unwrap()).unwrap();
        let objects = crate::game_folder::baseline::Objects {
            root: data.join("baseline/objects"),
        };
        let mut seen = 0;
        for (list, size) in [
            ("tracks.flags_circle", (28, 28)),
            ("tracks.flags_rectangle", (100, 64)),
            ("tracks.flags_rectangle_small", (40, 28)),
        ] {
            let name = format!("{}.image", texarray(list));
            for rel in UI_ERPS {
                let Some(f) = b.files.get(&ui_file(rel)) else {
                    continue;
                };
                let Some(r) = Erp::read_matching(&objects.path(&f.sha256), |n| n == name)
                    .unwrap()
                    .pop()
                else {
                    continue;
                };
                let stock = r.fragments[0].data().unwrap();
                let add = head(0x46, size.0, size.1, 1, 0);
                assert_eq!(fit(&add, &stock, list), None, "{list}");
                seen += 1;
                break;
            }
        }
        assert_eq!(seen, 3);
    }
}

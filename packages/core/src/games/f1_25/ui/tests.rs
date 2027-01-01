#[test]
fn a_second_menu_build_takes_its_frames_from_the_cache() {
    use crate::erp::pack::frame_cache;
    use swofty_formats::erp::{Erp, HEADER_LEN, MAGIC};
    let dir = std::env::temp_dir().join(format!("swofty-ui-frames-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let screen: Vec<u8> = (0..24u32 << 10)
        .map(|i| (i % 251) as u8 ^ (i / 1021) as u8)
        .collect();
    let added: Vec<u8> = screen.iter().rev().copied().collect();
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&3u32.to_le_bytes());
    let src = dir.join("src.erp");
    let ui = "eaid://ui_package/screens/a.ui";
    let archive = Erp {
        header,
        version: 3,
        resources: vec![frame_cache::zstd_resource(ui, "UIDF", &screen)],
    }
    .to_bytes()
    .unwrap();
    std::fs::write(&src, archive).unwrap();
    let packer = Packer::cached(dir.join("zstd"));
    let write = |dst: &Path| {
        let patch: Patch = Box::new(|d: &[u8]| Ok([d, b"edited"].concat()));
        let new = (
            "eaid://ui_package/screens/b.ui".to_owned(),
            "UIDF",
            vec![added.clone()],
        );
        write_archive(
            &src,
            dst,
            vec![(ui, 0, patch)],
            vec![new],
            &ArchiveWriter::new(&packer),
        )
        .unwrap();
        std::fs::read(dst).unwrap()
    };
    let first = write(&dir.join("first/a.erp"));
    assert_eq!(frame_cache::marked_in(&first), 0);
    assert_eq!(frame_cache::mark(&dir.join("zstd")), 2);
    let second = write(&dir.join("second/a.erp"));
    assert_eq!(frame_cache::marked_in(&second), 2);
    let data = |bytes: &[u8]| -> Vec<Vec<u8>> {
        let erp = Erp::parse(bytes).unwrap();
        erp.resources
            .iter()
            .map(|r| r.fragments[0].data().unwrap())
            .collect()
    };
    assert_eq!(data(&second), data(&first));
    assert_eq!(data(&first), [[&screen[..], b"edited"].concat(), added]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a stock F1 25 folder"]
fn the_car_category_screen_gets_its_addon_boxes_within_the_loader_rules() {
    let stock = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_GAME").expect("set"));
    let out = std::env::temp_dir().join(format!("swofty-car-category-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let input = |rel: &str| stock.join(rel);
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    let written = car_category_boxes(
        &input,
        &|_, _| None,
        &out,
        &mut lines,
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert_eq!(written, car_category::ARCHIVES, "{warnings:?}");
    assert!(warnings.is_empty(), "{warnings:?}");
    for rel in car_category::ARCHIVES {
        let dst = out.join(ui_file(rel));
        let ui = read_frag(&dst, car_category::UI, car_category::UI_FRAGMENT).unwrap();
        let scene = read_frag(&dst, car_category::SCENE, 0).unwrap();
        assert!(car_category::taken(&ui, &scene).unwrap(), "{rel}");
        for k in 0..car_category::SLOTS {
            let text = String::from_utf8_lossy(&ui).into_owned();
            for want in [
                car_category::slot(k),
                car_category::entry(k),
                car_category::command(k),
            ] {
                assert!(text.contains(&want), "{rel}: {want}");
            }
        }
    }
    let again = car_category_boxes(
        &|rel: &str| out.join(rel),
        &|_, _| None,
        &out,
        &mut Vec::new(),
        &mut Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(again.is_empty(), "boxes are added once");
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a stock F1 25 folder"]
fn the_era_rows_and_car_category_boxes_write_each_archive_once() {
    let stock = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_GAME").expect("set"));
    let out = std::env::temp_dir().join(format!("swofty-picker-rows-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let input = |rel: &str| stock.join(rel);
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    WRITTEN.with(|w| w.borrow_mut().clear());
    let written = picker_rows(
        true,
        &input,
        &|_, _| None,
        &out,
        &mut lines,
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let wrote = WRITTEN.with(|w| w.take());
    let all = [era::ARCHIVES[0], era::ARCHIVES[1], car_category::ARCHIVES[1]];
    assert_eq!(written, all, "{warnings:?}");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        lines,
        [
            "ui: the Grand Prix and Time Trial era picker gets Built In and Addons rows in 2 archive(s)"
                .to_owned(),
            format!(
                "ui: the Car Category screen gets {} addon box slot(s) in 2 archive(s)",
                car_category::SLOTS
            ),
        ]
    );
    let world = input(&ui_file(era::ARCHIVES[0]));
    let title = read_frag(&world, era::TITLE_SCENE, 0).unwrap();
    for rel in all {
        let before = Erp::parse(&std::fs::read(input(&ui_file(rel))).unwrap()).unwrap();
        let after = Erp::parse(&std::fs::read(out.join(ui_file(rel))).unwrap()).unwrap();
        let mut edited: BTreeMap<&str, (usize, Vec<u8>)> = BTreeMap::new();
        let frag = |name: &str, i: usize| before.find(name).unwrap().fragments[i].data().unwrap();
        if era::ARCHIVES.contains(&rel) {
            let ui = era::build_ui(&frag(era::UI, era::UI_FRAGMENT)).unwrap();
            let scene = era::build_scene(&frag(era::SCENE, 0), &title).unwrap();
            edited.insert(era::UI, (era::UI_FRAGMENT, ui));
            edited.insert(era::SCENE, (0, scene));
        }
        if car_category::ARCHIVES.contains(&rel) {
            let ui = car_category::build_ui(&frag(car_category::UI, car_category::UI_FRAGMENT)).unwrap();
            let scene = car_category::build_scene(&frag(car_category::SCENE, 0)).unwrap();
            edited.insert(car_category::UI, (car_category::UI_FRAGMENT, ui));
            edited.insert(car_category::SCENE, (0, scene));
        }
        let added = if era::ROW_FADE && era::ARCHIVES.contains(&rel) {
            2
        } else {
            0
        };
        assert_eq!(after.resources.len(), before.resources.len() + added, "{rel}");
        for (old, new) in before.resources.iter().zip(&after.resources) {
            assert_eq!(new.name, old.name, "{rel}");
            assert_eq!(new.fragments.len(), old.fragments.len(), "{rel}: {}", old.name);
            for (i, (a, b)) in old.fragments.iter().zip(&new.fragments).enumerate() {
                match edited.get(old.name.as_str()) {
                    Some((at, data)) if *at == i => {
                        assert!(b.data().unwrap() == *data, "{rel}: {} {i}", old.name)
                    }
                    Some(_) => assert!(b.data().unwrap() == a.data().unwrap(), "{rel}: {} {i}", old.name),
                    None => assert!(
                        b.raw().unwrap() == a.raw().unwrap(),
                        "{rel}: {} {i} is not copied as it is",
                        old.name
                    ),
                }
            }
        }
        if added > 0 {
            let fade = era::fade(
                &read_frag(&world, era::FADE_SOURCE, 0).unwrap(),
                &read_frag(&world, &format!("{}.image", era::FADE_SOURCE), 0).unwrap(),
                era::FADE,
            )
            .unwrap();
            let tail = &after.resources[before.resources.len()..];
            assert_eq!(tail[0].name, era::FADE);
            assert_eq!(tail[1].name, format!("{}.image", era::FADE));
            assert!(tail[0].fragments[0].data().unwrap() == fade[0]);
            let image: Vec<Vec<u8>> = tail[1].fragments.iter().map(|f| f.data().unwrap()).collect();
            assert!(image == fade[1..]);
        }
    }
    let mut wrote = wrote;
    wrote.sort();
    let mut want: Vec<PathBuf> = all.iter().map(|rel| out.join(ui_file(rel))).collect();
    want.sort();
    assert_eq!(
        wrote, want,
        "each archive is written once, straight to where it goes"
    );
    let mut fade = Vec::new();
    if era::ROW_FADE {
        let made = era::fade(
            &read_frag(&world, era::FADE_SOURCE, 0).unwrap(),
            &read_frag(&world, &format!("{}.image", era::FADE_SOURCE), 0).unwrap(),
            era::FADE,
        )
        .unwrap();
        fade.push((era::FADE.to_owned(), era::SRV_KIND, vec![made[0].clone()]));
        fade.push((
            format!("{}.image", era::FADE),
            era::SURFACE_KIND,
            made[1..].to_vec(),
        ));
    }
    for rel in all {
        let stock_at = input(&ui_file(rel));
        let frag = |name: &str, i: usize| read_frag(&stock_at, name, i).unwrap();
        let mut at = stock_at.clone();
        if era::ARCHIVES.contains(&rel) {
            let ui = era::build_ui(&frag(era::UI, era::UI_FRAGMENT)).unwrap();
            let scene = era::build_scene(&frag(era::SCENE, 0), &title).unwrap();
            let next = out.join("two-passes/era").join(ui_file(rel));
            let patches: Vec<(&str, usize, Patch)> = vec![
                (era::UI, era::UI_FRAGMENT, Box::new(move |_| Ok(ui))),
                (era::SCENE, 0, Box::new(move |_| Ok(scene))),
            ];
            write_archive(
                &at,
                &next,
                patches,
                fade.clone(),
                &ArchiveWriter::new(&Packer::default()),
            )
            .unwrap();
            at = next;
        }
        if car_category::ARCHIVES.contains(&rel) {
            let ui = car_category::build_ui(&frag(car_category::UI, car_category::UI_FRAGMENT)).unwrap();
            let scene = car_category::build_scene(&frag(car_category::SCENE, 0)).unwrap();
            let next = out.join("two-passes/cars").join(ui_file(rel));
            let patches: Vec<(&str, usize, Patch)> = vec![
                (
                    car_category::UI,
                    car_category::UI_FRAGMENT,
                    Box::new(move |_| Ok(ui)),
                ),
                (car_category::SCENE, 0, Box::new(move |_| Ok(scene))),
            ];
            write_archive(
                &at,
                &next,
                patches,
                Vec::new(),
                &ArchiveWriter::new(&Packer::default()),
            )
            .unwrap();
            at = next;
        }
        assert!(
            std::fs::read(&at).unwrap() == std::fs::read(out.join(ui_file(rel))).unwrap(),
            "{rel} is not byte for byte what the era picker's and then the Car Category's own pass write"
        );
    }
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_FLOW_FRONTEND, a stock flow_frontend.erp"]
fn the_career_content_select_gets_its_rows_within_the_loader_rules() {
    let src = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_FLOW_FRONTEND").expect("set"));
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    let (ui, type_ui, scene, templates) = career_row(&src, &|_, _| None, &mut lines, &mut warnings)
        .unwrap()
        .expect("a stock archive takes the rows");
    let out = std::env::temp_dir().join(format!("swofty-career-row-{}", std::process::id()));
    let dst = out.join("flow_frontend.erp");
    write_archive(
        &src,
        &dst,
        vec![
            (career_select::UI, 0, Box::new(move |_| Ok(ui))),
            (career_select::TYPE_UI, 0, Box::new(move |_| Ok(type_ui))),
            (career_select::SCENE, 0, Box::new(move |_| Ok(scene))),
            (
                career_select::TEMPLATES,
                career_select::TEMPLATES_FRAGMENT,
                Box::new(move |_| Ok(templates)),
            ),
        ],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = ui_file(career_select::ARCHIVE);
    let report = check::archive_files(&[(name.as_str(), src.as_path(), dst.as_path())]).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    assert_eq!(
        lines,
        ["ui: the career content select gets Built In and Addons rows"]
    );
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_FLOW_FRONTEND, a stock flow_frontend.erp"]
fn the_main_menu_gets_its_rows_within_the_loader_rules() {
    let src = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_FLOW_FRONTEND").expect("set"));
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    let (scene, templates) = main_menu_rows(&src, None, &mut lines, &mut warnings)
        .unwrap()
        .expect("a stock archive takes the rows");
    assert!(warnings.is_empty(), "{warnings:?}");
    let out = std::env::temp_dir().join(format!("swofty-home-rows-{}", std::process::id()));
    let dst = out.join("flow_frontend.erp");
    write_archive(
        &src,
        &dst,
        vec![
            (home_rows::SCENE, 0, Box::new(move |_| Ok(scene))),
            (
                home_rows::TEMPLATES,
                home_rows::TEMPLATES_FRAGMENT,
                Box::new(move |_| Ok(templates)),
            ),
        ],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = ui_file(home_rows::ARCHIVE);
    let report = check::archive_files(&[(name.as_str(), src.as_path(), dst.as_path())]).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    assert_eq!(lines, ["ui: the main menu gets rows of cards"]);
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_COMMON_FRONT_END, a stock common_front_end.erp"]
fn the_player_card_strip_binds_its_visibility_within_the_loader_rules() {
    let src = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_COMMON_FRONT_END").expect("set"));
    let ui = read_frag(&src, home_rows::PLAYERCARD, 0).unwrap();
    assert!(!home_rows::has_strip_binding(&ui).unwrap());
    let out = home_rows::hide_strip(&ui).unwrap();
    assert!(home_rows::has_strip_binding(&out).unwrap());
    let dir = std::env::temp_dir().join(format!("swofty-strip-{}", std::process::id()));
    let dst = dir.join("common_front_end.erp");
    write_archive(
        &src,
        &dst,
        vec![(home_rows::PLAYERCARD, 0, Box::new(move |_| Ok(out)))],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = ui_file(home_rows::PLAYERCARD_ARCHIVE);
    let report = check::archive_files(&[(name.as_str(), src.as_path(), dst.as_path())]).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_PERSISTENT, a stock persistent.erp"]
fn the_main_menu_navigation_routes_and_entries_are_added_within_the_loader_rules() {
    let src = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_PERSISTENT").expect("set"));
    let routes = read_frag(&src, F1_WORLD_ROUTES, 0).unwrap();
    let out = patch::f1_world_routes(&routes).unwrap();
    let home_routes = read_frag(&src, ROUTES, 0).unwrap();
    let home_out = patch::routes(&home_routes, Vec::new(), Vec::new(), &routes).unwrap();
    let customisation = read_frag(&src, CUSTOMISATION_ROUTES, 0).unwrap();
    let customisation_out = patch::customisation_routes(&customisation, &routes).unwrap();
    customisation_built(&home_out, &customisation_out, None).unwrap();
    let flows = read_frag(&src, FLOWS, 0).unwrap();
    let flows_out = patch::f1_world_entries(&flows).unwrap();
    let dir = std::env::temp_dir().join(format!("swofty-f1routes-{}", std::process::id()));
    let dst = dir.join("persistent.erp");
    write_archive(
        &src,
        &dst,
        vec![
            (F1_WORLD_ROUTES, 0, Box::new(move |_| Ok(out))),
            (ROUTES, 0, Box::new(move |_| Ok(home_out))),
            (CUSTOMISATION_ROUTES, 0, Box::new(move |_| Ok(customisation_out))),
            (FLOWS, 0, Box::new(move |_| Ok(flows_out))),
        ],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = ui_file("persistent.erp");
    let report = check::archive_files(&[(name.as_str(), src.as_path(), dst.as_path())]).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let written = read_frag(&dst, F1_WORLD_ROUTES, 0).unwrap();
    let p = swofty_formats::pkg::Pkg::parse(&written).unwrap();
    let text = format!("{:?}", p.root);
    assert!(text.contains(patch::BACK_HOME_FROM_CONTAINER) && text.contains(patch::HOME_BACK_ROUTE));
    assert!(patch::has_route(
        &read_frag(&dst, ROUTES, 0).unwrap(),
        "fe_home",
        patch::CUSTOMISATION_ROUTE
    ));
    assert!(patch::has_route(
        &read_frag(&dst, CUSTOMISATION_ROUTES, 0).unwrap(),
        patch::CUSTOMISATION_GROUP,
        patch::BACK_HOME_FROM_CONTAINER
    ));
    let flows_written = read_frag(&dst, FLOWS, 0).unwrap();
    let text = format!(
        "{:?}",
        swofty_formats::pkg::Pkg::parse(&flows_written).unwrap().root
    );
    for entry in [
        patch::TIME_TRIAL_ENTRY,
        patch::GRAND_PRIX_ENTRY,
        patch::RETURN_ENTRY,
    ] {
        assert!(text.contains(entry), "{entry}");
    }
    assert!(text.contains("time_trial") && text.contains("grand_prix_new"));
    use node::{NodeExt, ObjExt};
    let route_text = |data: &[u8], group: &str, id: &str| {
        let p = swofty_formats::pkg::Pkg::parse(data).unwrap();
        let r = p
            .root
            .o()
            .unwrap()
            .at("RouteGroupings")
            .unwrap()
            .a()
            .unwrap()
            .iter()
            .filter(|g| g.o().unwrap().str_at("Id").ok() == Some(group))
            .flat_map(|g| g.o().unwrap().at("Routes").unwrap().a().unwrap().iter())
            .find(|r| r.o().unwrap().str_at("Id").ok() == Some(id))
            .unwrap()
            .clone();
        let cmds = r.o().unwrap().at("Commands").unwrap().a().unwrap();
        cmds.iter()
            .map(|c| {
                let c = c.o().unwrap();
                let attrs: Vec<String> = c
                    .at("Attributes")
                    .unwrap()
                    .a()
                    .unwrap()
                    .iter()
                    .map(|a| {
                        let a = a.o().unwrap();
                        format!("{}={}", a.str_at("Id").unwrap(), a.str_at("Value").unwrap())
                    })
                    .collect();
                format!(
                    "{} [{}] after {}",
                    c.str_at("Type").unwrap(),
                    attrs.join(", "),
                    c.str_at("Dependencies").unwrap_or("-")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let ours = route_text(
        &read_frag(&dst, ROUTES, 0).unwrap(),
        "fe_home",
        patch::SHOWROOM_ROUTE,
    );
    let stock = route_text(&home_routes, "fe_home", "f1_world");
    let hub = route_text(&routes, "fe_f1_world", "showroom");
    assert!(
        hub.contains("OpenScreen [Id=4, Target=fe_showroom] after 3"),
        "{hub}"
    );
    let expected = format!("{stock}\nTriggerSubRoute [Id=7, SubRoute=showroom, Target=fe_f1_world] after 6");
    assert_eq!(
        ours, expected,
        "the main menu's Showroom route is fe_home's own f1_world route, then the hub's own showroom route"
    );
    assert!(stock.contains("open_no_input"), "{stock}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_FLOW_FRONTEND, a stock flow_frontend.erp"]
fn the_session_end_hand_over_lands_on_the_activity_container_within_the_loader_rules() {
    let src = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_FLOW_FRONTEND").expect("set"));
    let ui = read_frag(&src, FRONTEND_TRANSITION, 0).unwrap();
    let out = patch::frontend_transition(&ui).unwrap();
    assert_ne!(ui, out);
    assert!(patch::frontend_transition(&out).is_err(), "patched once only");
    let dir = std::env::temp_dir().join(format!("swofty-transition-{}", std::process::id()));
    let dst = dir.join("flow_frontend.erp");
    write_archive(
        &src,
        &dst,
        vec![(FRONTEND_TRANSITION, 0, Box::new(move |_| Ok(out)))],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = ui_file("flow_frontend.erp");
    let report = check::archive_files(&[(name.as_str(), src.as_path(), dst.as_path())]).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let written = read_frag(&dst, FRONTEND_TRANSITION, 0).unwrap();
    let text = format!("{:?}", swofty_formats::pkg::Pkg::parse(&written).unwrap().root);
    assert!(text.contains(patch::RETURN_ENTRY));
    std::fs::remove_dir_all(&dir).ok();
}

const SETUP_ROUTE: &str = "career_wizard_driver_career_progressive";

#[test]
#[ignore = "needs SWOFTY_STOCK_DATABASES, a stock databases.erp"]
fn a_databases_erp_an_earlier_build_wrote_is_written_again_the_same() {
    let stock = PathBuf::from(std::env::var_os("SWOFTY_STOCK_DATABASES").expect("set"));
    assert!(
        marks::launcher_entries("databases.erp", &stock)
            .unwrap()
            .is_empty()
    );
    let dir = std::env::temp_dir().join(format!("swofty-databases-again-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let packer = Packer::default();
    let archives = ArchiveWriter::new(&packer);
    let state = || vec![("page".to_owned(), node::s("home"))];
    let once = dir.join("once/databases.erp");
    write_databases(&(stock.clone(), once.clone()), state(), &archives).unwrap();
    assert_eq!(
        marks::launcher_entries("databases.erp", &once).unwrap(),
        [
            "the tooltip mod_menu",
            "the tooltip mod_menu_offline",
            "the tooltip swofty_adjust",
            "the ui data swofty",
            "the icon list settings.swofty_addons",
        ]
    );
    let twice = dir.join("twice/databases.erp");
    write_databases(&(once.clone(), twice.clone()), state(), &archives).unwrap();
    assert_eq!(std::fs::read(&twice).unwrap(), std::fs::read(&once).unwrap());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_PERSISTENT, a stock persistent.erp"]
fn the_f1_world_entries_go_in_once() {
    let src = PathBuf::from(std::env::var_os("SWOFTY_STOCK_PERSISTENT").expect("set"));
    assert!(
        marks::launcher_entries("persistent.erp", &src)
            .unwrap()
            .is_empty()
    );
    let once = patch::f1_world_entries(&read_frag(&src, FLOWS, 0).unwrap()).unwrap();
    assert_eq!(patch::f1_world_entries(&once).unwrap(), once);
}

fn choice(id: &str, addon: &str, values: &[&str]) -> serde_json::Value {
    let states: Vec<serde_json::Value> = values
        .iter()
        .enumerate()
        .map(|(i, v)| serde_json::json!({ "value": v, "text": v, "command": format!("swofty_set:{addon}:{id}:{i}") }))
        .collect();
    serde_json::json!({ "id": id, "type": "choice", "binds": "native", "label": id.replace('_', " "),
                        "description": format!("About {id}."), "current": 0, "states": states })
}

fn core_with(id: &str, on: bool) -> SessionSettings {
    let states: Vec<serde_json::Value> = [true, false]
        .iter()
        .enumerate()
        .map(|(i, v)| serde_json::json!({ "value": v, "text": v.to_string(), "command": format!("swofty_set:{CORE_ID}:{id}:{i}") }))
        .collect();
    serde_json::from_value(serde_json::json!({
        "schema": 1, "profile": "t", "restart_command": "swofty_restart",
        "addons": [{
            "id": CORE_ID, "name": "SwoftyMod", "version": "0.2.13", "enabled": true, "locked": true,
            "enable_commands": ["", ""],
            "options": [{ "id": id, "type": "toggle", "binds": "native", "label": id, "current": usize::from(!on),
                          "states": states }]
        }]
    }))
    .unwrap()
}

#[test]
fn the_season_picker_splits_unless_swoftymod_turns_it_off() {
    let none: SessionSettings = serde_json::from_value(serde_json::json!({
        "schema": 1, "profile": "t", "restart_command": "swofty_restart", "addons": []
    }))
    .unwrap();
    assert!(
        season_picker_split(&none),
        "a settings.json without the option keeps the split"
    );
    assert!(season_picker_split(&core_with("split_season_picker", true)));
    assert!(!season_picker_split(&core_with("split_season_picker", false)));
    let panel_off = core_with("show_launcher_panel", false);
    assert!(
        season_picker_split(&panel_off),
        "another SwoftyMod toggle leaves it alone"
    );
    assert!(!panel_shown(&panel_off));
}

#[test]
fn swoftymod_declares_the_season_picker_toggle_on() {
    let core = crate::addons::builtin::core_manifest();
    let o = core
        .options
        .iter()
        .find(|o| o.id == "split_season_picker")
        .expect("declared");
    assert_eq!(o.default, serde_json::Value::Bool(true));
}

#[test]
fn swoftymod_leaves_career_gp_year_off_by_default() {
    let core = crate::addons::builtin::core_manifest();
    let option = core
        .options
        .iter()
        .find(|o| o.id == "career_gp_year")
        .expect("declared");
    assert_eq!(option.default, serde_json::Value::Bool(false));
}

fn setup_settings() -> SessionSettings {
    let addon = "t.progressive";
    let years: Vec<String> = (2016..=2026).map(|y| y.to_string()).collect();
    let years: Vec<&str> = years.iter().map(String::as_str).collect();
    let mut dev = choice("dev_probe", addon, &["off", "on"]);
    dev["hidden"] = true.into();
    let mut start = choice("start_season", addon, &years);
    start["hidden"] = true.into();
    serde_json::from_value(serde_json::json!({
        "schema": 1, "profile": "t", "restart_command": "swofty_restart",
        "addons": [{
            "id": addon, "name": "Progressive", "version": "0.1.0", "author": "t",
            "description": "Every season takes that year's grid.", "enabled": true, "locked": false,
            "enable_commands": [format!("swofty_enable:{addon}:0"), format!("swofty_enable:{addon}:1")],
            "options": [
                choice("show_hud", addon, &["on", "off"]),
                start,
                choice("rnd_mode", addon, &["real_life", "base", "hybrid"]),
                choice("team_moves", addon, &["follow_driver", "choose"]),
                dev,
            ],
            "career_setup": { "route": SETUP_ROUTE, "title": "Progressive Career",
                              "options": ["start_season", "rnd_mode", "team_moves"] }
        }]
    }))
    .unwrap()
}

fn stock_input() -> impl Fn(&str) -> PathBuf {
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
    let game = std::env::var_os("SWOFTY_STOCK_GAME").map(PathBuf::from);
    move |rel: &str| match (b.files.get(rel), &game) {
        (Some(f), _) => objects.path(&f.sha256),
        (None, Some(game)) => game.join(rel),
        (None, None) => panic!("no stock {rel} (SWOFTY_STOCK_GAME reads the files the baseline lacks)"),
    }
}

fn groupings(path: &Path, res: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let p = swofty_formats::pkg::Pkg::parse(&read_frag(path, res, 0).unwrap()).unwrap();
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for g in p.root.o().unwrap().at("RouteGroupings").unwrap().a().unwrap() {
        let go = g.o().unwrap();
        let gid = go.str_at("Id").unwrap().to_owned();
        for r in go.at("Routes").unwrap().a().unwrap() {
            let rid = r.o().unwrap().str_at("Id").unwrap().to_owned();
            out.entry(gid.clone())
                .or_default()
                .insert(rid, node::canonical(r));
        }
    }
    out
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn a_career_setup_page_builds_within_the_loader_rules() {
    let input = stock_input();
    let settings = setup_settings();
    let out = std::env::temp_dir().join(format!("swofty-career-setup-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let built = build(
        &settings,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(
        built
            .screens
            .contains_key(&format!("{UI_DIR}/{}", home_rows::CUSTOMISATION_FLAG)),
        "{:?}",
        built.warnings
    );
    let persistent = ui_file("persistent.erp");
    let report = check::archive_files(&[(
        persistent.as_str(),
        input(&persistent).as_path(),
        out.join(&persistent).as_path(),
    )])
    .unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let home = format!("swofty_setup_{SETUP_ROUTE}");
    let rows = format!("swofty_addon_{SETUP_ROUTE}_0");
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.contains(&format!("career setup page {home}"))),
        "{:?}",
        built.lines
    );
    let session: BTreeMap<&str, bool> = built
        .session
        .iter()
        .map(|s| (s.name.as_str(), s.view_model))
        .collect();
    assert_eq!(session.get(home.as_str()), Some(&false));
    assert_eq!(session.get(rows.as_str()), Some(&true));

    let options = input(&ui_file("flow_options.erp"));
    let stock = check::ArchiveUi::read("flow_options.erp", &options).unwrap();
    let mut edited = check::ArchiveUi::read("flow_options.erp", &options).unwrap();
    for name in [&home, &rows] {
        let data = std::fs::read(&built.screens[&format!("{UI_DIR}/{name}.ui")]).unwrap();
        edited.resources.insert(
            format!("eaid://ui_package/screens/{name}.ui"),
            ("UIDF".to_owned(), vec![data]),
        );
    }
    let report = check::archives(&[edited], &[stock], catalog::stock(), catalog::engine()).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");

    let rows_ui = std::fs::read(&built.screens[&format!("{UI_DIR}/{rows}.ui")]).unwrap();
    let rows_ui = String::from_utf8_lossy(&rows_ui);
    for id in ["start_season", "rnd_mode", "team_moves"] {
        assert!(
            rows_ui.contains(&format!("swofty_next:t.progressive:{id}")),
            "{id}"
        );
    }
    assert!(!rows_ui.contains("t.progressive:show_hud"));
    let page = std::fs::read(&built.screens[&format!("{UI_DIR}/swofty_addon_0.ui")]).unwrap();
    let page = String::from_utf8_lossy(&page);
    assert!(page.contains("swofty_next:t.progressive:team_moves"));
    for hidden in ["dev_probe", "start_season"] {
        assert!(
            !page.contains(&format!("t.progressive:{hidden}")),
            "a hidden option stays off ADDON SETTINGS: {hidden}"
        );
    }

    let (src_p, dst_p) = (
        input(&ui_file("persistent.erp")),
        out.join(ui_file("persistent.erp")),
    );
    for res in [ROUTES, GAME_ROUTES, WIZARD_ROUTES] {
        let (before, after) = (groupings(&src_p, res), groupings(&dst_p, res));
        for (gid, routes) in &before {
            for (rid, r) in routes {
                assert_eq!(after[gid].get(rid), Some(r), "{res}: {gid}.{rid} changed");
            }
        }
    }
    let after = groupings(&dst_p, ROUTES);
    let entry = &after["fe_career_dlc_select"][SETUP_ROUTE];
    for want in [home.as_str(), "options_flow"] {
        assert!(entry.contains(want), "{entry}");
    }
    assert!(!entry.contains("career_wizard_season_length_select"), "{entry}");
    assert!(entry.contains("Customisation"), "{entry}");
    let ids: Vec<&str> = after[&home].keys().map(String::as_str).collect();
    assert_eq!(
        ids,
        [
            "back",
            "close",
            "confirm",
            "open",
            "open_no_input",
            "open_options"
        ]
    );
    assert!(after[&home]["back"].contains("frontend_flow"));
    assert!(after[&home]["confirm"].contains("career_season_setup_flow"));
    let wizard = groupings(&dst_p, WIZARD_ROUTES);
    let back = &wizard["career_wizard_season_length_select"][&format!("back_{SETUP_ROUTE}")];
    for want in [
        home.as_str(),
        "options_flow",
        "career_wizard_summary",
        "slice_gen_screen_title",
        "Customisation",
        "AutoFocus",
    ] {
        assert!(back.contains(want), "{want}: {back}");
    }
    assert!(after[&home]["back"].contains("AutoFocus"));

    let stock_built = build(
        &setup_settings_without(),
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(!stock_built.lines.iter().any(|l| l.contains("career setup")));
    assert_eq!(
        read_frag(&src_p, WIZARD_ROUTES, 0).unwrap(),
        read_frag(&out.join(ui_file("persistent.erp")), WIZARD_ROUTES, 0).unwrap()
    );
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn a_hub_tab_page_builds_within_the_loader_rules() {
    let input = stock_input();
    let mut settings = setup_settings();
    for o in settings.addons[0]
        .options
        .iter_mut()
        .filter(|o| o.id == "rnd_mode")
    {
        o.hidden = true;
    }
    settings.addons[0].hub_tab = Some(crate::manifest::HubTab {
        name: "progressive".into(),
        title: "Progressive Settings".into(),
        options: vec!["rnd_mode".into(), "team_moves".into()],
        data_group: "f1_career_progressive".into(),
    });
    let out = std::env::temp_dir().join(format!("swofty-hub-tab-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    let written = hub_tabs(
        &settings,
        &input,
        &|_, _| None,
        &out,
        &mut lines,
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert_eq!(written, hub::ARCHIVES);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("ui: hub tabs copy "), "{lines:?}");
    assert_eq!(
        lines[2],
        "ui: t.progressive has a hub tab template swofty_hub_progressive for f1_career_progressive careers in 2 \
         archive(s); its rows read view_model_data.hud_swofty_hub_progressive"
    );
    let templates = |path: &Path| -> BTreeMap<String, String> {
        let p =
            swofty_formats::pkg::Pkg::parse(&read_frag(path, hub::UI, hub::UI_FRAGMENT).unwrap()).unwrap();
        p.root
            .o()
            .unwrap()
            .at("Templates")
            .unwrap()
            .a()
            .unwrap()
            .iter()
            .map(|t| (t.name().to_owned(), node::canonical(t)))
            .collect()
    };
    let options = input(&ui_file(hub::OPTIONS));
    let options_file = ErpFile::open(&options).unwrap();
    let names =
        |f: &ErpFile| -> BTreeSet<String> { f.erp.resources.iter().map(|r| r.name.clone()).collect() };
    let mut shared = BTreeSet::new();
    for rel in hub::SHARED {
        shared.extend(names(&ErpFile::open(&input(&ui_file(rel))).unwrap()));
    }
    for rel in hub::ARCHIVES {
        let (before, after) = (
            templates(&input(&ui_file(rel))),
            templates(&out.join(ui_file(rel))),
        );
        for (name, t) in &before {
            assert_eq!(after.get(name), Some(t), "{rel}: {name} changed");
        }
        assert_eq!(after.len(), before.len() + 1, "{rel}");
        let page = &after["swofty_hub_progressive"];
        for want in [
            "#view_model_data.hud_swofty_hub_progressive.title",
            "#view_model_data.hud_swofty_hub_progressive.o0.label",
            "#view_model_data.hud_swofty_hub_progressive.o0.value",
            "#view_model_data.hud_swofty_hub_progressive.o1.label",
            "#view_model_data.hud_swofty_hub_progressive.o1.value",
            "swofty_next:t.progressive:rnd_mode",
            "swofty_prev:t.progressive:rnd_mode",
            "swofty_next:t.progressive:team_moves",
            "About rnd_mode.",
            "swofty_adjust",
            "options/options_edit_screen",
        ] {
            assert!(page.contains(want), "{rel}: {want}");
        }
        for unwanted in [
            "o2.label",
            "dataContext",
            "tab_content_emails_panel",
            "messages_panel",
            "email_list",
        ] {
            assert!(!page.contains(unwanted), "{rel}: {unwanted}");
        }

        let (src, dst) = (
            ErpFile::open(&input(&ui_file(rel))).unwrap(),
            ErpFile::open(&out.join(ui_file(rel))).unwrap(),
        );
        let (stock, built) = (names(&src), names(&dst));
        assert!(stock.is_subset(&built), "{rel}");
        let added: BTreeSet<String> = built.difference(&stock).cloned().collect();
        assert!(!added.is_empty(), "{rel}");
        for r in &src.erp.resources {
            if r.name == hub::UI {
                continue;
            }
            let got = dst.erp.resources.iter().find(|d| d.name == r.name).unwrap();
            assert_eq!(got.hash, r.hash, "{rel}: {} changed", r.name);
        }
        let mut available = shared.clone();
        available.extend(built.iter().cloned());
        for name in &added {
            let copy = dst.load(dst.erp.find(name).unwrap()).unwrap();
            let original = options_file.load(options_file.erp.find(name).unwrap()).unwrap();
            assert_eq!(copy.kind, original.kind, "{rel}: {name}");
            assert_eq!(copy.fragments.len(), original.fragments.len(), "{rel}: {name}");
            for (a, b) in copy.fragments.iter().zip(&original.fragments) {
                let data = a.data().unwrap();
                assert_eq!(data, b.data().unwrap(), "{rel}: {name}");
                for r in hub::references(&data) {
                    if !r.starts_with("eaid://ui_package/") || hub::resolves(&available, &r) {
                        continue;
                    }
                    assert!(
                        !hub::resolves(&names(&options_file), &r),
                        "{rel}: {name} uses {r}, which the archive lacks"
                    );
                }
            }
        }
        for scene in hub::SCENES {
            assert!(available.contains(scene), "{rel}: {scene}");
        }

        let built_ui =
            Pkg::parse(&read_frag(&out.join(ui_file(rel)), hub::UI, hub::UI_FRAGMENT).unwrap()).unwrap();
        let tab = built_ui
            .root
            .o()
            .unwrap()
            .at("Templates")
            .unwrap()
            .a()
            .unwrap()
            .iter()
            .find(|t| t.name() == "swofty_hub_progressive")
            .unwrap();
        let on = node::canonical(&node::prop(node::boolv(true), None));
        let shown = |n: &Node| {
            n.props()
                .unwrap()
                .get("visible")
                .is_none_or(|v| node::canonical(v) == on)
        };
        let kids: Vec<&str> = tab
            .slot(node::CHILDREN)
            .unwrap()
            .iter()
            .filter(|c| c.is_node())
            .map(|c| c.name())
            .collect();
        assert_eq!(
            kids,
            [
                "fade_on",
                "tool_tip_interface",
                "hide_title",
                "hide_filter",
                "hide_scroll_bar",
                "about",
                "description",
                "row_0",
                "row_1"
            ],
            "{rel}"
        );
        for r in ["row_0", "row_1"] {
            let toggle = tab.child(r).unwrap().child("toggle").unwrap();
            assert_eq!(toggle.type_code(), "UIGP", "{rel}");
            assert!(!shown(toggle.child("indicator").unwrap()), "{rel}");
        }
        let scene = read_frag(&out.join(ui_file(rel)), hub::PAGE_SCENE, 0).unwrap();
        let scene = Pkg::parse(&scene).unwrap();
        assert!(idf::xref_mismatches(&scene).unwrap().is_empty(), "{rel}");
        assert!(idf::id_problems(&scene).unwrap().is_empty(), "{rel}");
        let scene = idf::scenes(&scene).unwrap()[0].o().unwrap().at("scene").unwrap();
        let parts: Vec<(&str, bool, &Node)> = tab
            .slot(node::CHILDREN)
            .unwrap()
            .iter()
            .filter(|c| c.is_node())
            .filter_map(|c| {
                let step = c
                    .slot(node::COMPONENT)
                    .ok()?
                    .first()?
                    .a()
                    .ok()?
                    .last()?
                    .o()
                    .ok()?;
                let at = idf::find(scene, step.str_at("debugName").ok()?)?;
                Some((c.name(), shown(c), at))
            })
            .collect();
        assert!(parts.iter().any(|p| p.0 == "row_0" && p.1), "{rel}");
        assert!(parts.iter().any(|p| p.0 == "description" && p.1), "{rel}");
        for (shown, _, at) in parts.iter().filter(|p| p.1) {
            for (hidden, _, over) in parts.iter().filter(|p| !p.1) {
                assert!(
                    idf::find(over, idf::elem_name(at)).is_none(),
                    "{rel}: hidden {hidden} covers {shown}"
                );
            }
        }
    }
    settings.addons[0].hub_tab = None;
    let none = hub_tabs(
        &settings,
        &input,
        &|_, _| None,
        &out,
        &mut Vec::new(),
        &mut Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(none.is_empty());
    std::fs::remove_dir_all(&out).ok();
}

fn resume_rows() -> Vec<crate::stdlib::careers::ResumeRow> {
    use crate::stdlib::careers::ResumeRow;
    let row = |index: usize, mode: &str, driver: &str, severity: &str, status: &str| ResumeRow {
        index,
        mode: mode.into(),
        key: format!("slot{index}"),
        group: "f1_career_2026".into(),
        game_mode: "driver_career_26".into(),
        ready: severity == "ready",
        loadable: true,
        severity: severity.into(),
        status: status.into(),
        badge: if mode == "my_team" {
            "My Team"
        } else {
            "Driver Career"
        }
        .into(),
        driver: driver.into(),
        team: "Williams Renault".into(),
        colour: Some(0x00ff_8800),
        season: Some(2),
        race: Some(4),
        played: Some(1_795_093_120),
        addons: Vec::new(),
        sponsors: Vec::new(),
        sponsors_only: false,
    };
    vec![
        row(0, "driver", "Nigel Mansell", "ready", "Ready"),
        row(1, "my_team", "Team Save", "missing", "Missing: F1 1990"),
        row(
            2,
            "driver",
            "Ayrton Senna",
            "version",
            "Mismatched version of F1 1990",
        ),
    ]
}

#[test]
fn addon_sections_use_stock_headers_and_keep_focus_on_the_settings() -> crate::Result<()> {
    let Some(game) = std::env::var_os("F1_25_DIR").map(PathBuf::from) else {
        return Ok(());
    };
    let options = game.join(ui_file("flow_options.erp"));
    let frontend = game.join(ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&options, CONTAINER, 1)?,
        &read_frag(&frontend, FE_CAREER, 0)?,
        &read_frag(&frontend, FE_HOME, 0)?,
        &read_frag(&options, CONTAINER, 0)?,
    )?;
    let stock = check::ArchiveUi::read("flow_options.erp", &options)?;
    let mut edited = stock.clone();
    let mut settings = setup_settings();
    let opts = &mut settings.addons[0].options;
    opts[0].section = Some("Display".into());
    opts[0].in_session = true;
    opts[1].section = Some("Hidden".into());
    opts[2].section = Some("Career".into());
    opts[3].section = Some("Career".into());
    let flow = pages::entries(&settings.addons, &[], &[]);
    let session = pages::session_entries(&flow);
    for (entries, homes, career) in [
        (&flow, pages::home_plan(1), true),
        (&session, pages::session_home_plan(1), false),
    ] {
        let screens = pages::build_with_homes(&src, &TILES, entries, &homes)?;
        let name = &entries[0].screen;
        let (_, bytes) = screens.order.into_iter().find(|(id, _)| id == name).unwrap();
        let scr = node::first_screen_of(&bytes)?;
        let header = scr.child("section_row_0")?;
        assert_eq!(header.type_code(), "UIGP");
        assert!(header.slot(node::EVENTS)?.is_empty());
        let label = header.child("label")?.props()?.at("text")?.o()?;
        assert_eq!(label.str_at("value")?, "Display");
        assert!(!kids_named(&scr, "section_row_1"));
        assert_eq!(kids_named(&scr, "section_row_2"), career);
        let opened = scr
            .child("Action")?
            .slot(node::EVENTS)?
            .iter()
            .filter_map(Node::as_obj)
            .find(|e| e.str_at("eventName").ok() == Some("opened_screen"))
            .unwrap();
        let focus = opened.at("signals")?.a()?.last().unwrap().o()?;
        assert_eq!(focus.str_at("to_pin_name")?, "focus");
        assert_eq!(focus.str_at("to_object_name")?, format!("{name}.row_0"));
        edited.resources.insert(
            format!("eaid://ui_package/screens/{name}.ui"),
            ("UIDF".to_owned(), vec![bytes]),
        );
    }
    let report = check::archives(&[edited], &[stock], catalog::stock(), catalog::engine())?;
    assert!(report.hard.is_empty(), "{:?}", report.hard);
    Ok(())
}

#[test]
fn visible_when_uses_stock_rows_and_the_same_option_ids_on_both_pages() -> crate::Result<()> {
    let Some(game) = std::env::var_os("F1_25_DIR").map(PathBuf::from) else {
        return Ok(());
    };
    let options = game.join(ui_file("flow_options.erp"));
    let frontend = game.join(ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&options, CONTAINER, 1)?,
        &read_frag(&frontend, FE_CAREER, 0)?,
        &read_frag(&frontend, FE_HOME, 0)?,
        &read_frag(&options, CONTAINER, 0)?,
    )?;
    let stock = check::ArchiveUi::read("flow_options.erp", &options)?;
    let mut edited = stock.clone();
    let mut settings = setup_settings();
    let opts = &mut settings.addons[0].options;
    opts[2].in_session = true;
    opts[2].section = Some("Advanced".into());
    opts[2].visible_when = vec![swofty_addon::option::VisibilityTest {
        source: 0,
        state: 0,
        negate: false,
    }];
    opts[3].section = Some("Advanced".into());
    pages::link_option_pages(&mut settings.addons, &[]);
    let plan = serde_json::to_value(&settings.addons[0].option_pages).unwrap();
    assert_eq!(plan["home"][1]["option"], 2);
    assert_eq!(plan["pause"], serde_json::json!([{"option":2,"heading":true}]));
    let flow = pages::entries(&settings.addons, &[], &[]);
    let (_, setup) = pages::build_setup_page(&src, &flow[0], flow[0].setup.unwrap())?;
    assert!(!kids_named(&node::first_screen_of(&setup)?, "row_focus"));
    let session = pages::session_entries(&flow);
    for (entries, homes, index) in [
        (&flow, pages::home_plan(1), 1),
        (&session, pages::session_home_plan(1), 0),
    ] {
        let screens = pages::build_with_homes(&src, &TILES, entries, &homes)?;
        let problems = check::screens(&screens.order, &screens.view_models)?;
        assert!(problems.is_empty(), "{problems:?}");
        let name = &entries[0].screen;
        let (_, bytes) = screens.order.into_iter().find(|(id, _)| id == name).unwrap();
        let scr = node::first_screen_of(&bytes)?;
        let header = scr.child("section_row_2")?;
        assert!(header.slot(node::EVENTS)?.is_empty());
        assert_eq!(
            header.props()?.at("visible")?.o()?.str_at("dbentry")?,
            format!("heading{index}")
        );
        let row = scr.child("row_2")?;
        for key in ["visible", "enabled"] {
            assert_eq!(
                row.props()?.at(key)?.o()?.str_at("dbentry")?,
                format!("row{index}")
            );
        }
        assert_eq!(scr.child("row_focus")?.type_code(), "MVCD");
        assert_eq!(scr.child("settings_refresh")?.type_code(), "TIME");
        assert!(scr.props()?.get("allowVMBinding").is_some());
        assert!(scr.child("row_focus")?.props()?.get("allowVMBinding").is_none());
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("swofty_settings_poll"));
        assert!(text.contains(&format!("swofty_row_down:{index}")));
        assert!(text.contains("swofty_next:t.progressive:rnd_mode"));
        assert!(text.contains("o2.text"));
        edited.resources.insert(
            format!("eaid://ui_package/screens/{name}.ui"),
            ("UIDF".to_owned(), vec![bytes]),
        );
    }
    let report = check::archives(&[edited], &[stock], catalog::stock(), catalog::engine())?;
    assert!(report.hard.is_empty(), "{:?}", report.hard);
    Ok(())
}

#[test]
fn graph_rows_keep_native_adjustment_and_report_focus_on_both_pages() -> crate::Result<()> {
    let mut settings = setup_settings();
    let o = &mut settings.addons[0].options[2];
    o.graph =
        Some(serde_json::from_value(serde_json::json!({"id":"pedal","label":"Throttle","x":"ms"})).unwrap());
    o.in_session = true;
    check_addon_pages(&mut settings, |_, scr, bytes| {
        let text = String::from_utf8_lossy(bytes);
        assert!(text.contains("swofty_row_focus:"));
        assert!(text.contains("swofty_next:t.progressive:rnd_mode"));
        assert!(kids_named(scr, "description"));
        assert!(!kids_named(scr.child("tooltips")?, "select"));
        Ok(())
    })
}

#[test]
fn action_buttons_use_select_in_both_menus_without_a_value_command() -> crate::Result<()> {
    let mut settings = setup_settings();
    // Keep a pause page to inspect when this action is restricted to the main menu.
    settings.addons[0].options[0].in_session = true;
    let o = &mut settings.addons[0].options[2];
    o.kind = crate::manifest::OptionType::Action;
    o.states.clear();
    for in_session in [true, false] {
        settings.addons[0].options[2].in_session = in_session;
        check_addon_pages(&mut settings, |pause, scr, bytes| {
            let text = String::from_utf8_lossy(bytes);
            assert_eq!(text.contains("swofty_action:2"), !pause || in_session);
            assert!(!text.contains("swofty_next:t.progressive:rnd_mode"));
            if !pause || in_session {
                assert!(text.contains("o2.text"));
                assert!(kids_named(scr.child("tooltips")?, "select"));
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn keybind_buttons_select_the_manifest_index_in_both_menus() -> crate::Result<()> {
    let mut settings = setup_settings();
    let o = &mut settings.addons[0].options[2];
    o.kind = crate::manifest::OptionType::Keybind;
    o.in_session = true;
    check_addon_pages(&mut settings, |_, scr, bytes| {
        let text = String::from_utf8_lossy(bytes);
        assert!(text.contains("swofty_bind:2"));
        assert!(text.contains("swofty_bind_next:2"));
        assert!(text.contains("o2.text"));
        assert!(!text.contains("swofty_next:t.progressive:rnd_mode"));
        assert!(kids_named(scr.child("tooltips")?, "select"));
        Ok(())
    })
}

fn check_addon_pages(
    settings: &mut SessionSettings,
    check: impl Fn(bool, &Node, &[u8]) -> crate::Result<()>,
) -> crate::Result<()> {
    let Some(game) = std::env::var_os("F1_25_DIR").map(PathBuf::from) else {
        return Ok(());
    };
    let options = game.join(ui_file("flow_options.erp"));
    let frontend = game.join(ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&options, CONTAINER, 1)?,
        &read_frag(&frontend, FE_CAREER, 0)?,
        &read_frag(&frontend, FE_HOME, 0)?,
        &read_frag(&options, CONTAINER, 0)?,
    )?;
    let stock = check::ArchiveUi::read("flow_options.erp", &options)?;
    let mut edited = stock.clone();
    pages::link_option_pages(&mut settings.addons, &[]);
    let flow = pages::entries(&settings.addons, &[], &[]);
    let session = pages::session_entries(&flow);
    for (entries, homes, pause) in [
        (&flow, pages::home_plan(1), false),
        (&session, pages::session_home_plan(1), true),
    ] {
        let screens = pages::build_with_homes(&src, &TILES, entries, &homes)?;
        let problems = check::screens(&screens.order, &screens.view_models)?;
        assert!(problems.is_empty(), "{problems:?}");
        let name = &entries[0].screen;
        let (_, bytes) = screens.order.into_iter().find(|(id, _)| id == name).unwrap();
        let scr = node::first_screen_of(&bytes)?;
        check(pause, &scr, &bytes)?;
        edited.resources.insert(
            format!("eaid://ui_package/screens/{name}.ui"),
            ("UIDF".to_owned(), vec![bytes]),
        );
    }
    let report = check::archives(&[edited], &[stock], catalog::stock(), catalog::engine())?;
    assert!(report.hard.is_empty(), "{:?}", report.hard);
    Ok(())
}

#[test]
fn the_resume_list_screen_has_a_row_per_career_that_raises_its_index() {
    let rows = resume_rows();
    let (screen, bytes) = {
        let Some(dir) = std::env::var_os("SWOFTY_STOCK_DATA") else {
            eprintln!("SWOFTY_STOCK_DATA is not set; skipping");
            return;
        };
        let _ = dir;
        let input = stock_input();
        let flow_options = input(&ui_file("flow_options.erp"));
        let flow_frontend = input(&ui_file("flow_frontend.erp"));
        let src = Sources::parse(
            &read_frag(&flow_options, CONTAINER, 1).unwrap(),
            &read_frag(&flow_frontend, FE_CAREER, 0).unwrap(),
            &read_frag(&flow_frontend, FE_HOME, 0).unwrap(),
            &read_frag(&flow_options, CONTAINER, 0).unwrap(),
        )
        .unwrap();
        pages::build_resume_page(&src, &rows).unwrap()
    };
    assert_eq!(screen, pages::RESUME_SCREEN);
    check_resume_nodes(&bytes, &rows);
    check_row_nodes(&bytes);
}

#[test]
fn a_row_that_cannot_load_raises_its_index_but_routes_nowhere() {
    let Some(_) = std::env::var_os("SWOFTY_STOCK_DATA") else {
        eprintln!("SWOFTY_STOCK_DATA is not set; skipping");
        return;
    };
    let mut rows = resume_rows();
    rows.truncate(1);
    rows[0].loadable = false;
    let input = stock_input();
    let flow_options = input(&ui_file("flow_options.erp"));
    let flow_frontend = input(&ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&flow_options, CONTAINER, 1).unwrap(),
        &read_frag(&flow_frontend, FE_CAREER, 0).unwrap(),
        &read_frag(&flow_frontend, FE_HOME, 0).unwrap(),
        &read_frag(&flow_options, CONTAINER, 0).unwrap(),
    )
    .unwrap();
    let (_, bytes) = pages::build_resume_page(&src, &rows).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains(&pages::row_command(0)));
    assert!(
        !text.contains(pages::CONTINUE_DRIVER),
        "no route to the continue screen"
    );
}

fn tint_of(n: &Node) -> Option<Vec<u8>> {
    use swofty_formats::pkg::Value;
    match &n
        .props()
        .ok()?
        .get("colourOverride")?
        .as_obj()?
        .get("value")?
        .as_val()?
        .value
    {
        Value::Raw(b) => Some(b.clone()),
        Value::Str(_) => None,
    }
}

fn visible_of(n: &Node) -> Option<bool> {
    n.props()
        .ok()?
        .get("visible")?
        .as_obj()?
        .get("value")?
        .as_val()
        .and_then(|v| match &v.value {
            swofty_formats::pkg::Value::Raw(b) => b.first().map(|b| *b == 1),
            swofty_formats::pkg::Value::Str(_) => None,
        })
}

fn check_row_nodes(bytes: &[u8]) {
    let p = Pkg::parse(bytes).unwrap();
    let scr = p.root.o().unwrap().at("Screens").unwrap().a().unwrap()[0].clone();
    let row = |name: &str| scr.child(name).unwrap();
    for name in ["row_0", "row_1", "row_2", "row_new", "row_delete"] {
        let r = row(name);
        for c in career_row::COLUMNS {
            assert!(r.child(c.name).is_ok(), "{name} has no {} column", c.name);
        }
    }
    for name in ["row_0", "row_1", "row_2", "row_new", "row_delete"] {
        assert_eq!(
            visible_of(row(name).child("indicator").unwrap()),
            Some(false),
            "{name} draws no stock strip"
        );
    }
    assert_eq!(
        tint_of(row("row_0").child("status").unwrap()),
        Some(pages::status_colour("ready").to_vec())
    );
    assert_eq!(
        tint_of(row("row_1").child("status").unwrap()),
        Some(pages::status_colour("missing").to_vec())
    );
    assert_eq!(
        tint_of(row("row_2").child("status").unwrap()),
        Some(pages::status_colour("version").to_vec())
    );
    assert_eq!(tint_of(row("row_new").child("status").unwrap()), None);
}

#[test]
fn a_team_colour_from_the_database_is_the_rgb_a_node_tints_with() {
    assert_eq!(pages::colour_rgb(0x00ff_8800), [0xff, 0x88, 0x00, 0xff]);
    assert_eq!(pages::colour_rgb(16746240), [0xff, 0x87, 0x00, 0xff]);
    let argb: i32 = -16723266;
    assert_eq!(
        pages::colour_rgb(argb as u32 & 0x00ff_ffff),
        [0x00, 0xd2, 0xbe, 0xff]
    );
}

fn check_resume_nodes(bytes: &[u8], rows: &[crate::stdlib::careers::ResumeRow]) {
    let p = Pkg::parse(bytes).unwrap();
    let scr = p.root.o().unwrap().at("Screens").unwrap().a().unwrap()[0].clone();
    assert_eq!(scr.name(), pages::RESUME_SCREEN);
    let text = String::from_utf8_lossy(bytes).into_owned();
    assert!(text.contains("CAREER") && !text.contains("RESUME CAREER"));
    assert!(kids_named(&scr, "row_new"), "the New Career row");
    assert!(text.contains(pages::NEW_CAREER_ROUTE) && text.contains("NEW CAREER"));
    assert!(kids_named(&scr, "row_delete"), "the Delete a career row");
    assert!(text.contains("DELETE A CAREER"));
    for r in rows {
        let kids: Vec<&str> = scr
            .slot(node::CHILDREN)
            .unwrap()
            .iter()
            .filter(|c| c.is_node())
            .map(|c| c.name())
            .collect();
        assert!(kids.contains(&pages::row_name(r.index).as_str()), "{kids:?}");
        assert!(text.contains(&pages::row_command(r.index)), "row {}", r.index);
        assert!(text.contains(&r.driver), "{}", r.driver);
        assert!(text.contains(&r.team), "{}", r.team);
    }
    assert!(!text.contains(pages::CONTINUE_DRIVER));
    assert!(!text.contains(pages::CONTINUE_MY_TEAM));
    assert!(text.contains("Last played 19/11/2026") && text.contains("Season 2, Race 4"));
    assert!(!text.contains('\u{b7}'), "the font has no middle dot");
}

fn kids_named(scr: &Node, name: &str) -> bool {
    scr.slot(node::CHILDREN)
        .unwrap()
        .iter()
        .any(|c| c.is_node() && c.name() == name)
}

fn assert_resolved_references(data: &[u8], input: Input, built: &[PathBuf]) {
    let mut have = BTreeSet::new();
    for path in built {
        let f = ErpFile::open(path).unwrap();
        have.extend(f.erp.resources.iter().map(|r| r.name.clone()));
    }
    for rel in ["flow_options.erp", "persistent.erp", "flow_persistent.erp"] {
        let f = ErpFile::open(&input(&ui_file(rel))).unwrap();
        have.extend(f.erp.resources.iter().map(|r| r.name.clone()));
    }
    let unresolved: Vec<String> = hub::references(data)
        .into_iter()
        .filter(|r| r.starts_with("eaid://ui_package/") && !hub::resolves(&have, r))
        .collect();
    assert!(
        unresolved.is_empty(),
        "the page references resources flow_options lacks: {unresolved:?}"
    );
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn the_resume_list_builds_within_the_loader_rules_and_routes_in_and_out() {
    let input = stock_input();
    let mut settings = setup_settings_without();
    settings.resume_list = resume_rows();
    settings.resume_list_on = true;
    let out = std::env::temp_dir().join(format!("swofty-resume-list-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let built = build(
        &settings,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.contains("Career list screen swofty_resume_list has 3 career row(s)")),
        "{:?}",
        built.lines
    );
    let persistent = ui_file("persistent.erp");
    let report = check::archive_files(&[(
        persistent.as_str(),
        input(&persistent).as_path(),
        out.join(&persistent).as_path(),
    )])
    .unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let name = pages::RESUME_SCREEN;
    let data = std::fs::read(&built.screens[&format!("{UI_DIR}/{name}.ui")]).unwrap();
    check_resume_nodes(&data, &settings.resume_list);
    assert_resolved_references(&data, &input, &[out.join(ui_file("persistent.erp"))]);
    let session: BTreeMap<&str, bool> = built
        .session
        .iter()
        .map(|s| (s.name.as_str(), s.view_model))
        .collect();
    assert_eq!(session.get(name), Some(&true));

    let options = input(&ui_file("flow_options.erp"));
    let stock = check::ArchiveUi::read("flow_options.erp", &options).unwrap();
    let mut edited = check::ArchiveUi::read("flow_options.erp", &options).unwrap();
    edited.resources.insert(
        format!("eaid://ui_package/screens/{name}.ui"),
        ("UIDF".to_owned(), vec![data]),
    );
    let report = check::archives(&[edited], &[stock], catalog::stock(), catalog::engine()).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");

    let (src_p, dst_p) = (input(&persistent), out.join(&persistent));
    let (before, after) = (groupings(&src_p, ROUTES), groupings(&dst_p, ROUTES));
    for (gid, routes) in &before {
        for (rid, r) in routes {
            if (gid.as_str(), rid.as_str()) == ("fe_home", "career") {
                continue;
            }
            assert_eq!(after[gid].get(rid), Some(r), "{gid}.{rid} changed");
        }
    }
    {
        let changed = after["fe_home"]["career"].clone();
        assert_ne!(
            before["fe_home"].get("career"),
            Some(&changed),
            "fe_home.career still opens the Career menu"
        );
        assert!(
            changed.contains(name) && changed.contains("options_flow"),
            "{changed}"
        );
        assert!(!changed.contains("fe_career"), "{changed}");
    }
    let career = before["fe_home"]["career"].clone();
    for gid in ["fe_career", "fe_career_dlc_select"] {
        let entry = &after[gid][pages::RESUME_ROUTE];
        for want in [name, "options_flow", "Migrate", "Customisation"] {
            assert!(entry.contains(want), "{gid}: {want}: {entry}");
        }
        assert!(!entry.contains("career_continue_driver"), "{entry}");
    }
    let ids: Vec<&str> = after[name].keys().map(String::as_str).collect();
    assert_eq!(
        ids,
        [
            "back",
            "close",
            "open",
            "open_no_input",
            "solo_career_continue_driver",
            "solo_career_continue_my_team",
            "swofty_new_career"
        ]
    );
    assert!(after[name]["solo_career_continue_driver"].contains("career_continue_driver"));
    assert!(after[name]["solo_career_continue_my_team"].contains("career_continue_my_team"));
    assert!(after[name]["solo_career_continue_driver"].contains("frontend_flow"));
    assert!(after[name]["back"].contains("fe_home") && !after[name]["back"].contains("fe_career"));
    assert!(after[name][pages::NEW_CAREER_ROUTE].contains("fe_career") && career.contains("fe_career"));
    for (id, stock) in [
        ("solo_career_continue_driver", "solo_career_continue_driver"),
        ("solo_career_continue_my_team", "solo_career_continue_my_team"),
    ] {
        let want = &before["fe_career"][stock];
        let got = &after[name][id];
        for step in [
            "Wait",
            "StartStandardWipe",
            "InputState",
            "TriggerSubRoute",
            "Migrate",
        ] {
            let in_stock = want.matches(&format!("Str(\"{step}\")")).count();
            let here = got.matches(&format!("Str(\"{step}\")")).count();
            assert!(here >= in_stock && here > 0, "{id}: {step}: {got}");
        }
        for kept in [
            "tran_pre_wipe_dly_gen",
            "ui_wipes/ui_wipe_standard_in.bk2",
            "tran_wipe_stndrd_in_dly_c",
        ] {
            assert!(got.contains(kept), "{id}: {kept}");
        }
    }

    let none = build(
        &setup_settings_without(),
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(!none.lines.iter().any(|l| l.contains("Resume Career list")));
    assert!(!none.screens.keys().any(|k| k.contains(name)));
    assert!(!groupings(&out.join(&persistent), ROUTES).contains_key(name));
    std::fs::remove_dir_all(&out).ok();
}

#[test]
fn the_row_columns_sit_inside_the_row_without_touching() {
    use career_row::{Align, COLUMNS};
    let mut spans: Vec<(f64, f64, &str)> = COLUMNS
        .iter()
        .map(|c| match c.align {
            Align::Start => (c.x, c.x + c.width, c.name),
            Align::End => (c.x - c.width, c.x, c.name),
        })
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(spans[0].0 >= 0.2 && spans.last().unwrap().1 <= 11.0, "{spans:?}");
    for w in spans.windows(2) {
        assert!(w[0].1 <= w[1].0, "{} runs into {}: {spans:?}", w[0].2, w[1].2);
    }
    assert_eq!(
        spans.last().unwrap().2,
        "status",
        "the status is the far right column"
    );
    assert!(COLUMNS.iter().all(|c| c.chars >= 8));
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn the_career_row_scene_is_the_stock_row_with_a_text_per_column() {
    let input = stock_input();
    let flow_options = input(&ui_file("flow_options.erp"));
    let bytes = career_row::row_scene(&read_frag(&flow_options, career_row::STOCK, 0).unwrap()).unwrap();
    let p = Pkg::parse(&bytes).unwrap();
    let root = idf::scenes(&p).unwrap()[0].o().unwrap().at("scene").unwrap();
    let all = idf::elements(root);
    let names: Vec<&str> = all.iter().skip(1).map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        names,
        ["tl", "br", "base", "driver", "team", "badge", "place", "status"]
    );
    let base = idf::find(root, "base").unwrap();
    assert_eq!(idf::param_str(base, "fileRef"), Some(career_row::STOCK));
    assert_eq!(idf::xref(base), Some(idf::scene_id(career_row::STOCK)));
    for c in career_row::COLUMNS {
        let e = idf::find(root, c.name).unwrap();
        assert_eq!(idf::param_str(e, "style"), Some(c.style));
        assert_eq!(
            idf::param_str(e, "wrapping"),
            Some("none"),
            "{}: no shrinking",
            c.name
        );
        assert!(
            e.as_obj()
                .unwrap()
                .get("anims")
                .and_then(Node::as_arr)
                .is_none_or(|a| a.items.is_empty())
        );
    }
    assert_eq!(
        idf::param_str(idf::find(root, "status").unwrap(), "halign"),
        Some("right")
    );
    assert_eq!(
        idf::param_str(idf::find(root, "driver").unwrap(), "halign"),
        Some("start")
    );
    let stock = read_frag(&flow_options, career_row::STOCK, 0).unwrap();
    let flow_frontend = input(&ui_file("flow_frontend.erp"));
    let src = Sources::parse(
        &read_frag(&flow_options, CONTAINER, 1).unwrap(),
        &read_frag(&flow_frontend, FE_CAREER, 0).unwrap(),
        &read_frag(&flow_frontend, FE_HOME, 0).unwrap(),
        &read_frag(&flow_options, CONTAINER, 0).unwrap(),
    )
    .unwrap();
    let (_, page) = pages::build_resume_page(&src, &resume_rows()).unwrap();
    assert_eq!(
        career_row::layout_problems(&page, &bytes, &stock).unwrap(),
        Vec::<String>::new()
    );
    let unbound = career_row::layout_problems(&page, &stock, &stock).unwrap();
    assert!(
        unbound.iter().any(|p| p.starts_with("row_0.driver "))
            && unbound.iter().any(|p| p.starts_with("row_new.status ")),
        "{unbound:?}"
    );
    let report = check::scene_edit(career_row::SCENE, &bytes, catalog::stock()).unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn with_no_careers_the_list_holds_the_new_career_row_alone() {
    let input = stock_input();
    let mut settings = setup_settings_without();
    settings.resume_list_on = true;
    let out = std::env::temp_dir().join(format!("swofty-resume-empty-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let built = build(
        &settings,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let name = pages::RESUME_SCREEN;
    let data = std::fs::read(&built.screens[&format!("{UI_DIR}/{name}.ui")]).unwrap();
    let p = Pkg::parse(&data).unwrap();
    let scr = p.root.o().unwrap().at("Screens").unwrap().a().unwrap()[0].clone();
    let rows: Vec<&str> = scr
        .slot(node::CHILDREN)
        .unwrap()
        .iter()
        .filter(|c| c.is_node() && c.name().starts_with("row_"))
        .map(|c| c.name())
        .collect();
    assert_eq!(rows, ["row_new"]);
    let text = String::from_utf8_lossy(&data).into_owned();
    assert!(text.contains("No careers yet") && text.contains(pages::NEW_CAREER_ROUTE));
    assert_resolved_references(&data, &input, &[out.join(ui_file("persistent.erp"))]);
    let persistent = ui_file("persistent.erp");
    let report = check::archive_files(&[(
        persistent.as_str(),
        input(&persistent).as_path(),
        out.join(&persistent).as_path(),
    )])
    .unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let after = groupings(&out.join(&persistent), ROUTES);
    assert!(after.contains_key(name) && after["fe_home"]["career"].contains(name));
    let off = build(
        &setup_settings_without(),
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(
        !off.screens.keys().any(|k| k.contains(name)),
        "the list is off without the flag"
    );
    std::fs::remove_dir_all(&out).ok();
}

fn addon_screens_settings(names: &[(&str, &str)]) -> SessionSettings {
    let mut s = setup_settings_without();
    let screens: Vec<serde_json::Value> = names
        .iter()
        .map(|(name, anchor)| {
            serde_json::json!({ "name": name, "file": format!("ui/{name}.ui"), "flow": "flow_options",
                                "anchor": anchor, "view_model": true })
        })
        .collect();
    s.ui = serde_json::from_value(serde_json::json!({
        "register": true, "strict": false, "recover": true, "screens": screens
    }))
    .unwrap();
    s
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn addon_screens_of_two_addons_join_the_options_flow_with_their_routes() {
    let input = stock_input();
    let settings = addon_screens_settings(&[
        ("l2a_first", "settings_container"),
        ("l2a_second", "settings_container"),
    ]);
    let out = std::env::temp_dir().join(format!("swofty-addon-screens-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    build(
        &settings,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let persistent = ui_file("persistent.erp");
    let after = groupings(&out.join(&persistent), ROUTES);
    for name in ["l2a_first", "l2a_second"] {
        assert!(after.contains_key(name), "{name} has no route group");
    }
    let stock = groupings(&input(&persistent), ROUTES);
    for (gid, routes) in &stock {
        for (rid, r) in routes {
            assert_eq!(after[gid].get(rid), Some(r), "{gid}.{rid} changed");
        }
    }
    let report = check::archive_files(&[(
        persistent.as_str(),
        input(&persistent).as_path(),
        out.join(&persistent).as_path(),
    )])
    .unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    std::fs::remove_dir_all(&out).ok();
}

fn setup_settings_without() -> SessionSettings {
    let mut s = setup_settings();
    s.addons[0].career_setup = None;
    s
}

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use swofty_formats::erp::{Erp, Fragment, HEADER_LEN, MAGIC, Resource, STORED, kind};
use swofty_formats::erp::{ErpFile, Packer};
use swofty_formats::pkg::{Node, Pkg};

use super::archives::*;
use super::menu_rows::*;
use super::picker_rows::*;
use super::*;
use crate::addons::builtin::CORE_ID;
const CACHED_SCREEN: &str = "eaid://ui_package/screens/a.ui";

fn one_screen_archive(path: &Path, screen: &[u8]) {
    use crate::erp::pack::frame_cache;
    use swofty_formats::erp::{Erp, HEADER_LEN, MAGIC};
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&3u32.to_le_bytes());
    let archive = Erp {
        header,
        version: 3,
        resources: vec![frame_cache::zstd_resource(CACHED_SCREEN, "UIDF", screen)],
    }
    .to_bytes()
    .unwrap();
    std::fs::write(path, archive).unwrap();
}

fn screen_bytes(seed: u8, len: u32) -> Vec<u8> {
    (0..len)
        .map(|i| ((i % 251) as u8 ^ (i / 1021) as u8).wrapping_add(seed))
        .collect()
}

fn cached_write(src: &Path, dst: &Path, tail: &'static [u8], archives: &ArchiveWriter) -> Vec<u8> {
    let patch: Patch = Box::new(move |d: &[u8]| Ok([d, tail].concat()));
    write_archive(src, dst, vec![(CACHED_SCREEN, 0, patch)], Vec::new(), archives).unwrap();
    std::fs::read(dst).unwrap()
}

fn real_writes() -> Vec<PathBuf> {
    archives::WRITTEN.with(|w| w.borrow().clone())
}

#[test]
fn a_second_ui_archive_write_the_same_links_the_first_from_the_archive_cache() {
    use crate::cache::archive_entry::kept_archives;
    let dir = std::env::temp_dir().join(format!("swofty-ui-archive-cache-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.erp");
    one_screen_archive(&src, &screen_bytes(1, 24 << 10));
    let (packer, cache) = (Packer::default(), dir.join("archives"));
    let archives = ArchiveWriter::new(&packer).cached(&cache);
    let first = cached_write(&src, &dir.join("first/a.erp"), b"edited", &archives);
    let second = cached_write(&src, &dir.join("second/a.erp"), b"edited", &archives);
    assert_eq!(second, first);
    assert_eq!(
        real_writes(),
        [dir.join("first/a.erp")],
        "the second write is a link"
    );
    let kept = kept_archives(&cache);
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(&kept[0]).unwrap(), first);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let inode = |p: &Path| std::fs::metadata(p).unwrap().ino();
        assert_eq!(inode(&dir.join("second/a.erp")), inode(&kept[0]));
    }
    let uncached = cached_write(
        &src,
        &dir.join("uncached/a.erp"),
        b"edited",
        &ArchiveWriter::new(&packer),
    );
    assert_eq!(uncached, first, "the cache changes no byte");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_changed_patch_or_source_makes_a_new_ui_archive_cache_entry() {
    use crate::cache::archive_entry::kept_archives;
    let dir = std::env::temp_dir().join(format!("swofty-ui-archive-cache-new-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.erp");
    one_screen_archive(&src, &screen_bytes(1, 24 << 10));
    let (packer, cache) = (Packer::default(), dir.join("archives"));
    let archives = ArchiveWriter::new(&packer).cached(&cache);
    let first = cached_write(&src, &dir.join("one/a.erp"), b"edited", &archives);
    let other_patch = cached_write(&src, &dir.join("two/a.erp"), b"edited again", &archives);
    assert_ne!(other_patch, first);
    assert_eq!(real_writes().len(), 2, "another patch is written");
    assert_eq!(kept_archives(&cache).len(), 2);
    one_screen_archive(&src, &screen_bytes(2, 25 << 10));
    let other_source = cached_write(&src, &dir.join("three/a.erp"), b"edited", &archives);
    assert_ne!(other_source, first);
    assert_eq!(real_writes().len(), 3, "another source is written");
    assert_eq!(kept_archives(&cache).len(), 3);
    let again = cached_write(&src, &dir.join("four/a.erp"), b"edited", &archives);
    assert_eq!(again, other_source);
    assert_eq!(real_writes().len(), 3, "and then linked");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_ui_archive_cache_entry_whose_bytes_changed_is_never_linked() {
    use crate::cache::archive_entry::{change_a_byte_in_place, kept_archives};
    let dir = std::env::temp_dir().join(format!("swofty-ui-archive-cache-changed-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.erp");
    one_screen_archive(&src, &screen_bytes(1, 24 << 10));
    let (packer, cache) = (Packer::default(), dir.join("archives"));
    let archives = ArchiveWriter::new(&packer).cached(&cache);
    let first = cached_write(&src, &dir.join("one/a.erp"), b"edited", &archives);
    let kept = kept_archives(&cache);
    assert_eq!(kept.len(), 1);
    change_a_byte_in_place(&kept[0]);
    let second = cached_write(&src, &dir.join("two/a.erp"), b"edited", &archives);
    assert_eq!(real_writes().len(), 2, "the changed archive is not linked");
    assert_eq!(second, first);
    let third = cached_write(&src, &dir.join("three/a.erp"), b"edited", &archives);
    assert_eq!(real_writes().len(), 2, "the archive written again is");
    assert_eq!(third, first);
    std::fs::remove_dir_all(&dir).ok();
}

use crate::addons::settings::{SessionSettings, UI_DIR};
use node::{NodeExt, ObjExt, arr, node, obj, s};

const MOD: &str = "F1 2012 Season";

fn pkg(root: Node) -> Vec<u8> {
    Pkg {
        name: *b"TEST",
        root,
        vca: Vec::new(),
        layout: None,
    }
    .to_bytes()
    .unwrap()
}

fn ui() -> Vec<u8> {
    pkg(obj(vec![(
        "Templates",
        arr(vec![node("dynamic_era_select", "UIGR", vec![], vec![], &[], &[])]),
    )]))
}

fn scene() -> Vec<u8> {
    pkg(obj(vec![(
        "scenelist",
        arr(vec![obj(vec![(
            "scene",
            obj(vec![("name", s("root")), ("children", arr(vec![]))]),
        )])]),
    )]))
}

fn resource(name: &str, ty: &str, frags: &[&[u8]]) -> Resource {
    let mut res = Resource {
        name: name.into(),
        kind: kind(ty).unwrap(),
        unk: vec![0; 6],
        fragments: frags
            .iter()
            .map(|d| Fragment::new(*b"temp", d.len() as u64, 0, STORED, d.to_vec()))
            .collect(),
        hash: [0; 16],
    };
    res.hash = res.content_hash().unwrap();
    res
}

fn archive(root: &Path, rel: &str, ui: &[u8]) -> PathBuf {
    let resources = vec![
        resource(era::UI, "UIDF", &[b"head", ui]),
        resource(era::SCENE, "UILayout", &[&scene()]),
        resource(era::TITLE_SCENE, "UILayout", &[&scene()]),
    ];
    write(root, rel, resources)
}

fn write(root: &Path, rel: &str, resources: Vec<Resource>) -> PathBuf {
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    header[4..8].copy_from_slice(&4u32.to_le_bytes());
    let mut erp = Erp {
        header,
        version: 4,
        resources,
    };
    let path = root.join(ui_file(rel));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, erp.to_bytes().unwrap()).unwrap();
    path
}

#[test]
fn an_addon_era_picker_that_cannot_be_read_is_left_as_it_is() {
    let root = std::env::temp_dir().join(format!("swofty-era-skip-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let full = ui();
    let odd = full[..full.len() / 2].to_vec();
    let why = Pkg::parse(&odd).unwrap_err().to_string();
    let game = root.join("game");
    for rel in era::ARCHIVES {
        archive(&game, rel, &odd);
    }
    let input = |rel: &str| game.join(rel);
    let out = root.join("out");
    let from_mod = |_: &str, res: &str| (res == era::UI).then(|| MOD.to_owned());
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    let written = era_rows(
        &input,
        &from_mod,
        &out,
        &mut lines,
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(written.is_empty());
    assert!(!out.exists(), "nothing is written");
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    for (w, rel) in warnings.iter().zip(era::ARCHIVES) {
        assert!(
            w.starts_with(&format!("ui: {MOD} has its own copy of the era picker in {rel},")),
            "{w}"
        );
        assert!(
            w.contains("the era picker boxes there are off while it's on"),
            "{w}"
        );
        assert!(w.contains(&why), "{w}");
    }

    let stock = |_: &str, _: &str| None;
    let e = era_rows(
        &input,
        &stock,
        &out,
        &mut Vec::new(),
        &mut Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err();
    assert!(e.to_string().contains(&why), "{e}");

    let world_only =
        |erp: &str, res: &str| (erp.ends_with(era::ARCHIVES[0]) && res == era::UI).then(|| MOD.to_owned());
    let mut warnings = Vec::new();
    let e = era_rows(
        &input,
        &world_only,
        &out,
        &mut Vec::new(),
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err();
    assert!(e.to_string().contains(&why), "{e}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains(era::ARCHIVES[0]), "{warnings:?}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn an_addon_era_picker_without_the_stock_templates_is_left_as_it_is() {
    let root = std::env::temp_dir().join(format!("swofty-era-templates-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("game");
    for rel in era::ARCHIVES {
        archive(&game, rel, &ui());
    }
    let input = |rel: &str| game.join(rel);
    let out = root.join("out");
    let from_mod = |_: &str, _: &str| Some(MOD.to_owned());
    let mut warnings = Vec::new();
    let written = era_rows(
        &input,
        &from_mod,
        &out,
        &mut Vec::new(),
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert!(written.is_empty());
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings.iter().all(|w| w.contains("time_trial_select not found")),
        "{warnings:?}"
    );
    let stock = |_: &str, _: &str| None;
    let e = era_rows(
        &input,
        &stock,
        &out,
        &mut Vec::new(),
        &mut Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err();
    assert!(e.to_string().contains("time_trial_select not found"), "{e}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_missing_era_picker_resource_stays_an_error() {
    let root = std::env::temp_dir().join(format!("swofty-era-missing-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let game = root.join("game");
    let mut odd = ui();
    odd.extend_from_slice(&[0; 4]);
    archive(&game, era::ARCHIVES[0], &odd);
    write(
        &game,
        era::ARCHIVES[1],
        vec![resource(era::UI, "UIDF", &[b"head", &odd])],
    );
    let input = |rel: &str| game.join(rel);
    let from_mod = |_: &str, _: &str| Some(MOD.to_owned());
    let mut warnings = Vec::new();
    let e = era_rows(
        &input,
        &from_mod,
        &root.join("out"),
        &mut Vec::new(),
        &mut warnings,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err();
    assert!(e.to_string().contains(era::SCENE), "{e}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    std::fs::remove_dir_all(&root).ok();
}

fn routes_settings(screens: &[(&str, &str)], routes: &[(&str, &str, &str, &str)]) -> SessionSettings {
    let mut s = addon_screens_settings(&[]);
    let screens: Vec<serde_json::Value> = screens
        .iter()
        .map(|(name, flow)| {
            serde_json::json!({ "name": name, "file": format!("ui/{name}.ui"), "flow": flow,
                                "anchor": "settings_container", "view_model": true })
        })
        .collect();
    let routes: Vec<serde_json::Value> = routes
        .iter()
        .map(|(addon, id, clone_of, opens)| {
            serde_json::json!({ "id": id, "addon": addon, "file": "routes_frontend_general.uir",
                                "clone_of": clone_of, "opens": opens })
        })
        .collect();
    s.ui = serde_json::from_value(serde_json::json!({
        "register": true, "strict": false, "recover": true, "screens": screens, "routes": routes
    }))
    .unwrap();
    s
}

#[test]
fn a_ui_route_is_refused_when_it_opens_nothing_the_build_lists() {
    let listed = ["page".to_owned()];
    let clones = |settings: &SessionSettings| addon_screens::route_clones(settings, &listed);
    let ok = routes_settings(
        &[("page", "flow_options")],
        &[("t.a", "open_page", "mail_container", "page")],
    );
    assert_eq!(clones(&ok).unwrap()[0].opens, "page");
    let e = clones(&routes_settings(
        &[("page", "flow_options")],
        &[("t.a", "open_x", "mail_container", "ghost")],
    ))
    .err()
    .unwrap()
    .to_string();
    assert!(
        e.contains("ghost") && e.contains("not a ui.screen of an enabled addon"),
        "{e}"
    );
    let e = clones(&routes_settings(
        &[("page", "flow_frontend")],
        &[("t.a", "open_x", "mail_container", "page")],
    ))
    .err()
    .unwrap()
    .to_string();
    assert!(e.contains("no flow entry") && e.contains("flow_frontend"), "{e}");
    let e = clones(&routes_settings(
        &[("page", "flow_options")],
        &[
            ("t.a", "open_x", "mail_container", "page"),
            ("t.b", "open_x", "credits", "page"),
        ],
    ))
    .err()
    .unwrap()
    .to_string();
    assert!(
        e.contains("t.a") && e.contains("t.b") && e.contains("open_x"),
        "{e}"
    );
}

fn id_of(n: &Node) -> Option<&str> {
    n.as_obj()?.get("Id")?.as_val()?.as_str()
}

fn stock_uir_groups(input: Input) -> Vec<(String, String, Node)> {
    let data = PathBuf::from(std::env::var_os("SWOFTY_STOCK_DATA").expect("set"));
    let baseline = std::fs::read_dir(data.join("baseline"))
        .unwrap()
        .flatten()
        .map(|e| e.path().join("baseline.json"))
        .find(|p| p.is_file())
        .unwrap();
    let b: crate::game_folder::baseline::Baseline =
        serde_json::from_slice(&std::fs::read(baseline).unwrap()).unwrap();
    let mut out = Vec::new();
    for rel in b
        .files
        .keys()
        .filter(|k| k.ends_with(".erp") && k.contains("ui_package"))
    {
        let path = input(rel);
        let file = ErpFile::open(&path).unwrap();
        let names: Vec<String> = file
            .erp
            .resources
            .iter()
            .filter(|r| r.name.ends_with(".uir"))
            .map(|r| r.name.clone())
            .collect();
        for name in names {
            let p = Pkg::parse(&read_frag(&path, &name, 0).unwrap()).unwrap();
            for g in p.root.o().unwrap().at("RouteGroupings").unwrap().a().unwrap() {
                out.push((rel.clone(), name.clone(), g.clone()));
            }
        }
    }
    out
}

fn positions_of(n: &Node, text: &str, at: &str, out: &mut BTreeSet<String>) {
    match n {
        Node::Val(v) if v.as_str() == Some(text) => {
            out.insert(at.to_owned());
        }
        Node::Obj(o) => {
            let attr = (
                o.get("Id").and_then(|i| i.as_val()).and_then(|v| v.as_str()),
                o.get("Value"),
            );
            if let (Some(name), Some(Node::Val(v))) = attr
                && v.as_str() == Some(text)
            {
                out.insert(format!("attr {name}"));
            }
            for (k, v) in &o.items {
                let key = k.as_str().unwrap_or_default();
                if matches!(v, Node::Val(_)) && key == "Value" && attr.0.is_some() {
                    continue;
                }
                positions_of(v, text, key, out);
            }
        }
        Node::Arr(a) => a.items.iter().for_each(|v| positions_of(v, text, at, out)),
        _ => {}
    }
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn the_stock_route_groups_retarget_by_the_screen_name_they_carry() {
    let input = stock_input();
    let groups = stock_uir_groups(&input);
    assert!(groups.len() > 150, "{}", groups.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut safe: Vec<String> = Vec::new();
    let mut files: BTreeSet<String> = BTreeSet::new();
    for (_, file, g) in &groups {
        files.insert(file.clone());
        let id = id_of(g).unwrap().to_owned();
        let source = g
            .o()
            .unwrap()
            .at("Attributes")
            .unwrap()
            .a()
            .unwrap()
            .iter()
            .find(|a| id_of(a) == Some("Source"))
            .map(|a| a.o().unwrap().str_at("Value").unwrap().to_owned());
        assert_eq!(
            source.as_deref(),
            Some(id.as_str()),
            "{file}: group {id} is not its own Source"
        );
        let mut at = BTreeSet::new();
        positions_of(g, &id, "", &mut at);
        seen.extend(at.iter().cloned());
        let routes = g.o().unwrap().at("Routes").unwrap().a().unwrap();
        let only_screen_routes = routes
            .iter()
            .all(|r| matches!(id_of(r), Some("open" | "open_no_input" | "close")));
        let mut targets = BTreeSet::new();
        for r in routes {
            for c in r.o().unwrap().at("Commands").unwrap().a().unwrap() {
                for a in c.o().unwrap().at("Attributes").unwrap().a().unwrap() {
                    if id_of(a) == Some("Target") {
                        targets.insert(a.o().unwrap().str_at("Value").unwrap().to_owned());
                    }
                }
            }
        }
        if only_screen_routes && targets == BTreeSet::from([id.clone()]) {
            safe.push(id);
        }
    }
    eprintln!("route files: {files:?}");
    eprintln!("positions of a group's own name: {seen:?}");
    eprintln!(
        "{} groups, {} screen-only groups: {safe:?}",
        groups.len(),
        safe.len()
    );
    let allowed: BTreeSet<String> = [
        "Id",
        "attr Source",
        "attr Target",
        "attr From",
        "attr To",
        "attr OverrideTarget",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(
        seen, allowed,
        "a group's own name sits only in these places, never in a Destination"
    );
    for name in [
        "mail_container",
        "social_hub_container",
        "player_profile_container",
        "credits",
    ] {
        assert!(safe.iter().any(|s| s == name) || name == "credits", "{name}");
    }
    assert!(safe.len() > 30, "{}", safe.len());
}

#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn a_ui_route_clones_a_stock_group_onto_an_addon_screen() {
    let input = stock_input();
    let settings = routes_settings(
        &[("l2b_page", "flow_options")],
        &[
            ("t.a", "open_l2b_page", "mail_container", "l2b_page"),
            ("t.a", "open_l2b_credits", "credits", "l2b_page"),
        ],
    );
    let out = std::env::temp_dir().join(format!("swofty-ui-route-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    build(
        &settings,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let persistent = ui_file("persistent.erp");
    let after = groupings(&out.join(&persistent), ROUTES);
    let stock = groupings(&input(&persistent), ROUTES);
    for (clone, base) in [
        ("open_l2b_page", "mail_container"),
        ("open_l2b_credits", "credits"),
    ] {
        let g = &after[clone];
        assert_eq!(
            g.keys().collect::<Vec<_>>(),
            stock[base].keys().collect::<Vec<_>>()
        );
        for (rid, text) in g {
            assert!(
                !text.contains(&format!("\"{base}\"")),
                "{clone}.{rid} still names {base}"
            );
        }
        assert!(
            g["open"].contains("\"l2b_page\""),
            "{clone}.open does not open the screen"
        );
        assert!(g["close"].contains("\"l2b_page\""));
    }
    for (gid, routes) in &stock {
        for (rid, r) in routes {
            assert_eq!(after[gid].get(rid), Some(r), "{gid}.{rid} changed");
        }
    }
    let report = check::archive_files(&[(
        persistent.as_str(),
        input(&persistent).as_path(),
        out.join(&persistent).as_path(),
    )])
    .unwrap();
    let hard: Vec<String> = report.hard.iter().map(ToString::to_string).collect();
    assert!(hard.is_empty(), "{hard:?}");
    let missing = routes_settings(
        &[("l2b_page", "flow_options")],
        &[("t.a", "open_x", "no_such_group", "l2b_page")],
    );
    let e = build(
        &missing,
        &input,
        &|_, _| None,
        &out,
        false,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("no_such_group") && e.contains("mail_container"), "{e}");
    std::fs::remove_dir_all(&out).ok();
}

fn tile_image_stock() -> impl Fn(&str) -> PathBuf {
    let stock = PathBuf::from(std::env::var_os("SWOFTY_STOCK_GAME").expect("set"));
    move |rel: &str| stock.join(rel)
}

fn write_stock_frontend(
    tag: &str,
    places: &[&str],
    writer: &Writer,
) -> (PathBuf, PathBuf, archive_writes::Frontend) {
    let input = tile_image_stock();
    let out = std::env::temp_dir().join(format!("swofty-tile-images-{}-{tag}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let src = input(&ui_file("flow_frontend.erp"));
    let dst = out.join(ui_file("flow_frontend.erp"));
    let places: Vec<String> = places.iter().map(|p| (*p).to_owned()).collect();
    let frontend = write_frontend(
        &(src.clone(), dst.clone()),
        &input,
        writer,
        true,
        &places,
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    (src, dst, frontend)
}

fn template_names(path: &Path) -> Vec<String> {
    let doc = swofty_formats::pkg::Pkg::parse(
        &read_frag(path, career_select::TEMPLATES, career_select::TEMPLATES_FRAGMENT).unwrap(),
    )
    .unwrap();
    doc.root
        .o()
        .unwrap()
        .at("Templates")
        .unwrap()
        .a()
        .unwrap()
        .iter()
        .filter(|t| t.is_node())
        .map(|t| t.name().to_owned())
        .collect()
}

fn resource_names(path: &Path) -> Vec<String> {
    ErpFile::open(path)
        .unwrap()
        .erp
        .resources
        .iter()
        .map(|r| r.name.clone())
        .collect()
}

#[test]
fn the_tile_images_flag_is_written_only_when_the_templates_are() {
    let dir = std::env::temp_dir().join(format!("swofty-tile-flag-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let flag = format!("{UI_DIR}/{}", tile_image::FLAG);
    let mut off = MenuBuild::default();
    write_flags(&dir.join("off"), &mut off, Default::default(), false, false).unwrap();
    assert!(!off.screens.contains_key(&flag));
    assert!(!dir.join("off").join(&flag).exists());
    let mut on = MenuBuild::default();
    write_flags(&dir.join("on"), &mut on, Default::default(), false, true).unwrap();
    assert!(on.screens.contains_key(&flag));
    assert_eq!(std::fs::read(dir.join("on").join(&flag)).unwrap(), b"1");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn only_home_and_career_images_call_for_the_templates() {
    let places = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert!(!tile_image::wanted(&[]));
    assert!(!tile_image::wanted(&places(&["f1_world", "car_category"])));
    assert!(tile_image::wanted(&places(&["home"])));
    assert!(tile_image::wanted(&places(&["career"])));
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a folder with the stock 2025_asset_groups/ui_package archives"]
fn a_tile_with_an_image_gets_the_era_tile_templates_and_their_component() {
    let (src, dst, frontend) = write_stock_frontend("on", &["home", "career"], &|_, _| None);
    assert!(frontend.tile_images_built, "{:?}", frontend.warnings);
    assert!(frontend.warnings.is_empty(), "{:?}", frontend.warnings);
    let names = template_names(&dst);
    for t in [tile_image::HOME_TEMPLATE, tile_image::ROW_TEMPLATE] {
        assert!(names.contains(&t.to_owned()), "{t} in {names:?}");
    }
    assert!(names.contains(&career_select::ADDON_TEMPLATE.to_owned()));
    let doc = swofty_formats::pkg::Pkg::parse(
        &read_frag(&dst, career_select::TEMPLATES, career_select::TEMPLATES_FRAGMENT).unwrap(),
    )
    .unwrap();
    let list = doc.root.o().unwrap().at("Templates").unwrap().a().unwrap();
    for (t, slot) in [
        (tile_image::HOME_TEMPLATE, "spawner_stacker_items"),
        (tile_image::ROW_TEMPLATE, career_select::ADDON_SLOT),
    ] {
        let tpl = list.iter().find(|n| n.is_node() && n.name() == t).unwrap();
        let image = tpl.child("image").unwrap();
        let bound = image
            .props()
            .unwrap()
            .get("textureOverride")
            .and_then(|n| n.o().ok())
            .and_then(|o| o.str_at("dbentry").ok());
        assert_eq!(bound, Some("image"));
        for kid in ["title", "enabled"] {
            tpl.child(kid).unwrap();
        }
        let title = tpl.child("title").unwrap().props().unwrap();
        let localised = title
            .get("localise")
            .and_then(|n| n.o().ok())
            .and_then(|o| o.str_at("dbentry").ok());
        assert_eq!(localised, Some("title_localised"));
        let layout = tpl.slot(node::LAYOUT).unwrap()[0].a().unwrap();
        assert_eq!(layout.len(), 1);
        assert_eq!(layout[0].o().unwrap().str_at("debugName").unwrap(), slot);
        let component = tpl.slot(node::COMPONENT).unwrap();
        assert_eq!(
            component[0].o().unwrap().str_at("debugName").unwrap(),
            tile_image::COMPONENT.trim_end_matches(".idf")
        );
        let (_, _, bad) = check::integrity(&doc.to_bytes().unwrap()).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
    }
    let before = resource_names(&src);
    let after = resource_names(&dst);
    let track_rows = [
        track_select::TT_STACK,
        track_select::TT_PILL,
        track_select::TT_HEADER,
        track_select_gp::SCENE,
        track_select_gp::STACK,
        track_select_gp::PILL,
    ];
    let added: Vec<&String> = after
        .iter()
        .filter(|n| !before.contains(n) && !track_rows.contains(&n.as_str()))
        .collect();
    assert!(
        added.iter().any(|n| n.as_str() == tile_image::COMPONENT),
        "{added:?}"
    );
    assert!(
        added
            .iter()
            .all(|n| n.starts_with("eaid://ui_package/art/") && !n.contains("/fe_buttons/")),
        "{added:?}"
    );
    let unique: std::collections::BTreeSet<&String> = after.iter().collect();
    assert_eq!(unique.len(), after.len(), "a resource name is written twice");
    let from = ErpFile::open(&tile_image_stock()(&ui_file(tile_image::SOURCE_ARCHIVE))).unwrap();
    let written = ErpFile::open(&dst).unwrap();
    for name in added {
        let a = from.load(from.erp.find(name).unwrap()).unwrap();
        let b = written.load(written.erp.find(name).unwrap()).unwrap();
        assert_eq!(a.fragments.len(), b.fragments.len(), "{name}");
        for (x, y) in a.fragments.iter().zip(&b.fragments) {
            assert_eq!(x.data().unwrap(), y.data().unwrap(), "{name}");
        }
    }
    std::fs::remove_dir_all(dst.parent().unwrap().ancestors().nth(2).unwrap()).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a folder with the stock 2025_asset_groups/ui_package archives"]
fn no_image_leaves_the_frontend_archive_as_it_was() {
    let (src, none, a) = write_stock_frontend("none", &[], &|_, _| None);
    let (_, other, b) = write_stock_frontend("other", &["f1_world", "car_category"], &|_, _| None);
    for f in [&a, &b] {
        assert!(!f.tile_images_built && f.warnings.is_empty(), "{:?}", f.warnings);
    }
    assert_eq!(std::fs::read(&none).unwrap(), std::fs::read(&other).unwrap());
    let names = template_names(&none);
    assert!(
        !names.iter().any(|n| n.starts_with("addon_tile_image")),
        "{names:?}"
    );
    let before = resource_names(&src);
    let track_rows = [
        track_select::TT_STACK,
        track_select::TT_PILL,
        track_select::TT_HEADER,
        track_select_gp::SCENE,
        track_select_gp::STACK,
        track_select_gp::PILL,
    ];
    assert!(
        resource_names(&none)
            .iter()
            .all(|n| before.contains(n) || track_rows.contains(&n.as_str()))
    );
    assert!(
        !resource_names(&none)
            .iter()
            .any(|n| n.contains("4x12_era_select"))
    );
    let stock_templates = swofty_formats::pkg::Pkg::parse(
        &read_frag(&src, career_select::TEMPLATES, career_select::TEMPLATES_FRAGMENT).unwrap(),
    )
    .unwrap();
    assert!(
        !stock_templates
            .root
            .o()
            .unwrap()
            .at("Templates")
            .unwrap()
            .a()
            .unwrap()
            .iter()
            .any(|n| n.is_node() && n.name().starts_with("addon_tile_image"))
    );
    std::fs::remove_dir_all(none.parent().unwrap().ancestors().nth(2).unwrap()).ok();
    std::fs::remove_dir_all(other.parent().unwrap().ancestors().nth(2).unwrap()).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a folder with the stock 2025_asset_groups/ui_package archives"]
fn an_addons_own_home_templates_keep_the_image_templates_off() {
    let (_, dst, f) = write_stock_frontend("own", &["home"], &|_, res| {
        (res == tile_image::TEMPLATES).then(|| "other.addon".to_owned())
    });
    assert!(!f.tile_images_built);
    assert!(
        f.warnings.iter().any(|w| w.contains("other.addon")),
        "{:?}",
        f.warnings
    );
    assert!(
        !template_names(&dst)
            .iter()
            .any(|n| n.starts_with("addon_tile_image"))
    );
    std::fs::remove_dir_all(dst.parent().unwrap().ancestors().nth(2).unwrap()).ok();
}

fn prop_of(n: &Node, key: &str) -> String {
    use node::NodeExt;
    n.props()
        .ok()
        .and_then(|p| p.get(key))
        .and_then(Node::as_obj)
        .and_then(|o| o.get("value"))
        .map(node::canonical)
        .unwrap_or_default()
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a stock F1 25 folder"]
fn the_time_trial_track_select_becomes_a_tabbed_list_within_the_loader_rules() {
    let on = node::canonical(&Node::Val(swofty_formats::pkg::Val::bool(true)));
    let stock = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_GAME").expect("set"));
    let out = std::env::temp_dir().join(format!("swofty-track-select-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let input = |rel: &str| stock.join(rel);
    let none = |_: &str, _: &str| None;
    let packer = Packer::default();
    let writer = ArchiveWriter::new(&packer);
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    let front = track_select::ARCHIVES[0];
    let mut edit = track_select::edit(&input, &none, front, &mut lines, &mut warnings)
        .unwrap()
        .expect("the stock screen takes the tabs");
    let rows = std::mem::take(&mut edit.rows);
    write_archive(
        &input(&ui_file(front)),
        &out.join(ui_file(front)),
        edit.patches(),
        rows,
        &writer,
    )
    .unwrap();
    let written =
        track_select::write_screen(&input, &none, &out, true, &mut lines, &mut warnings, &writer).unwrap();
    assert_eq!(written, [track_select::ARCHIVES[1]], "{warnings:?}");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(lines.last().unwrap().contains("in 2 archive(s)"), "{lines:?}");
    for rel in track_select::ARCHIVES {
        let dst = out.join(ui_file(rel));
        let ui = read_frag(&dst, track_select::UI, 0).unwrap();
        let scene = read_frag(&dst, track_select::SCENE, 0).unwrap();
        assert!(track_select::taken(&ui, &scene).unwrap(), "{rel}");
        let text = String::from_utf8_lossy(&ui).into_owned();
        for want in [
            track_select::ROWS,
            track_select::TABS,
            track_select::TAB_SELECTION,
            track_select::EMPTY,
            track_select::REFRESH,
            track_select::BASE_PRESSED,
            track_select::ADDON_PRESSED,
            track_select::EMPTY_TEXT,
            "Menu Trigger Left",
            "left_page_secondary_big_icon",
        ] {
            assert!(text.contains(want), "{rel}: {want}");
        }
        let mut screen = node::first_screen_of(&ui).unwrap();
        let list = node::NodeExt::find_mut(&mut screen, "carousel.carousel").unwrap();
        assert_eq!(
            node::NodeExt::type_code(list),
            "UILT",
            "{rel}: the carousel is a list"
        );
        for key in ["handleInput", "canPressSelect", "canPressBack"] {
            assert_eq!(prop_of(list, key), on, "{rel}: the list's {key}");
        }
        let row = node::NodeExt::find_mut(list, "entry_0.content").unwrap().clone();
        let row_text = node::canonical(&row);
        for want in [track_select::LENGTH, "circuit_empty"] {
            assert!(row_text.contains(want), "{rel}: the row has {want}");
        }
        assert!(
            !row_text.contains("circuit_title"),
            "{rel}: the row names the track's own circuit"
        );
        for tip in ["tooltip_left", "tooltip_right"] {
            let at = format!("track_tab_bar.weather_selector.{tip}");
            assert_eq!(
                prop_of(node::NodeExt::find_mut(&mut screen, &at).unwrap(), "visible"),
                on,
                "{rel}: {at}"
            );
        }
        let choice =
            node::NodeExt::find_mut(&mut screen, "weather.weather_selector.pages.entry_2.is_visible")
                .unwrap();
        let choice_text = node::canonical(choice);
        assert!(
            choice_text.contains("weather_selector.tooltip_left"),
            "{rel}: the weather prompts follow the wet choice"
        );
        let scene_text = String::from_utf8_lossy(&scene).into_owned();
        assert!(scene_text.contains(track_select::TT_STACK), "{rel}");
        let file = ErpFile::open(&dst).unwrap();
        for name in [
            track_select::TT_STACK,
            track_select::TT_PILL,
            track_select::TT_HEADER,
        ] {
            assert!(file.erp.find(name).is_ok(), "{rel} has {name}");
        }
        let names_of = |erp: &str, at: &Path| -> BTreeSet<String> {
            let mut names: BTreeSet<String> = ErpFile::open(at)
                .unwrap()
                .erp
                .resources
                .iter()
                .map(|r| r.name.clone())
                .collect();
            for shared in track_select::SHARED.iter().filter(|s| **s != erp) {
                let f = ErpFile::open(&input(&ui_file(shared))).unwrap();
                names.extend(f.erp.resources.iter().map(|r| r.name.clone()));
            }
            names
        };
        let names = names_of(rel, &dst);
        let gp_src = input(&ui_file(track_select::GP_ARCHIVE));
        let gp_names = names_of(track_select::GP_ARCHIVE, &gp_src);
        let gp_scene = "eaid://ui_package/art/screens/lobby/lobby_custom_track_select.idf";
        let mut absent_in_stock = BTreeSet::new();
        for (at, name, have) in [
            (
                input(&ui_file(rel)),
                track_select::SCENE,
                names_of(rel, &input(&ui_file(rel))),
            ),
            (gp_src.clone(), gp_scene, gp_names.clone()),
            (gp_src.clone(), track_select::STACK, gp_names.clone()),
            (gp_src.clone(), track_select::PILL, gp_names.clone()),
            (gp_src.clone(), track_select::HEADER, gp_names.clone()),
        ] {
            let refs = hub::references(&read_frag(&at, name, 0).unwrap());
            absent_in_stock.extend(refs.into_iter().filter(|r| !hub::resolves(&have, r)));
        }
        for name in [
            track_select::SCENE,
            track_select::TT_STACK,
            track_select::TT_PILL,
            track_select::TT_HEADER,
        ] {
            for r in hub::references(&read_frag(&dst, name, 0).unwrap()) {
                assert!(
                    absent_in_stock.contains(&r) || hub::resolves(&names, &r),
                    "{rel}: {name} uses {r}, which isn't there"
                );
            }
        }
        let pill = read_frag(&dst, track_select::TT_PILL, 0).unwrap();
        let pill = Pkg::parse(&pill).unwrap();
        let root = era::first_root(&pill).unwrap();
        let x = |name: &str| idf::position(idf::expect(root, name).unwrap()).unwrap_or_default()[0];
        let origin = track_select::row_origin(root).unwrap();
        let stock_round = 0.10;
        assert!(
            (origin + x("track_flag") - stock_round).abs() < 0.02,
            "{rel}: the flag starts at the row's edge"
        );
        assert!(
            (origin + x("round_stacker") - 5.68).abs() < 0.02,
            "{rel}: the length sits at the right"
        );
    }
    let mut again = Vec::new();
    for rel in track_select::ARCHIVES {
        let edit = track_select::edit(&|r: &str| out.join(r), &none, rel, &mut again, &mut warnings).unwrap();
        assert!(edit.is_none(), "{rel}: the tabs are added once");
    }
    std::fs::remove_dir_all(&out).ok();
}

#[test]
#[ignore = "needs SWOFTY_STOCK_GAME, a stock F1 25 folder"]
fn the_grand_prix_track_select_takes_tabs_within_the_loader_rules() {
    use node::NodeExt;
    let off = node::canonical(&Node::Val(swofty_formats::pkg::Val::bool(false)));
    let stock = std::path::PathBuf::from(std::env::var_os("SWOFTY_STOCK_GAME").expect("set"));
    let out = std::env::temp_dir().join(format!("swofty-gp-track-select-{}", std::process::id()));
    std::fs::remove_dir_all(&out).ok();
    let input = |rel: &str| stock.join(rel);
    let none = |_: &str, _: &str| None;
    let packer = Packer::default();
    let writer = ArchiveWriter::new(&packer);
    let (mut lines, mut warnings) = (Vec::new(), Vec::new());
    let front = track_select_gp::ARCHIVES[0];
    let edit = track_select_gp::edit(&input, &none, front, &mut lines, &mut warnings)
        .unwrap()
        .expect("the stock screen takes the tabs");
    write_archive(
        &input(&ui_file(front)),
        &out.join(ui_file(front)),
        vec![track_select_gp::Edit::patch(edit.ui)],
        edit.added,
        &writer,
    )
    .unwrap();
    let written =
        track_select_gp::write_container(&input, &none, &out, true, &mut lines, &mut warnings, &writer)
            .unwrap();
    assert_eq!(written, [track_select_gp::ARCHIVES[1]], "{warnings:?}");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(lines.last().unwrap().contains("in 2 archive(s)"), "{lines:?}");
    for rel in track_select_gp::ARCHIVES {
        let dst = out.join(ui_file(rel));
        let ui = read_frag(&dst, track_select_gp::UI, track_select_gp::FRAGMENT).unwrap();
        assert!(track_select_gp::has_tabs(&ui).unwrap(), "{rel}");
        let mut doc = Pkg::parse(&ui).unwrap();
        assert!(
            share_setup::has_row(&ui).unwrap(),
            "{rel}: the Share Car Setup row"
        );
        let teams = era::template_mut(doc.root.o_mut().unwrap(), share_setup::SCREEN).unwrap();
        let kids: Vec<&str> = teams
            .slot(node::CHILDREN)
            .unwrap()
            .iter()
            .filter(|k| k.is_node())
            .map(|k| k.name())
            .collect();
        let at = kids.iter().position(|k| *k == "banner").unwrap();
        assert_eq!(
            kids[at + 1..at + 3],
            [share_setup::ROW, share_setup::KEY],
            "{rel}: right after Equal Performance"
        );
        let row = node::canonical(teams.child(share_setup::ROW).unwrap());
        for want in [
            share_setup::SHOWN,
            share_setup::TITLE,
            share_setup::TEXT,
            share_setup::TITLE_NO,
            share_setup::TOOLTIP,
            share_setup::SLOT,
        ] {
            assert!(row.contains(want), "{rel}: the row has {want}");
        }
        let key = node::canonical(teams.child(share_setup::KEY).unwrap());
        for want in [share_setup::TOGGLE, share_setup::ACTION, share_setup::SHOWN] {
            assert!(key.contains(want), "{rel}: the button has {want}");
        }
        assert!(
            !key.contains("equal_performance_toggle"),
            "{rel}: the button leaves Equal Performance alone"
        );
        let teams = node::canonical(teams);
        for want in [
            share_setup::REFRESH,
            "equal_performance_toggle",
            share_setup::SCENE.trim_end_matches(".idf"),
        ] {
            assert!(teams.contains(want), "{rel}: the team select has {want}");
        }
        let teams = Pkg::parse(&read_frag(&dst, share_setup::SCENE, 0).unwrap()).unwrap();
        let stack = idf::expect(era::first_root(&teams).unwrap(), "panel_stacker").unwrap();
        let panels: Vec<String> = idf::elements(stack).into_iter().map(|(p, _)| p).collect();
        let slot = |name: &str| {
            panels
                .iter()
                .position(|p| p == name || p.ends_with(&format!(".{name}")))
        };
        assert!(
            slot("ecp_info").unwrap() < slot(share_setup::SLOT).unwrap(),
            "{panels:?}"
        );
        assert!(
            slot(share_setup::SLOT).unwrap() < slot("senna_info").unwrap(),
            "{panels:?}"
        );
        let tpl = era::template_mut(doc.root.o_mut().unwrap(), track_select_gp::TEMPLATE).unwrap();
        let text = node::canonical(tpl);
        for want in [
            track_select::TABS,
            track_select::TAB_SELECTION,
            track_select::EMPTY,
            track_select::READY,
            track_select::BASE_PRESSED,
            track_select::ADDON_PRESSED,
            track_select_gp::EMPTY_TEXT,
            track_select_gp::ROUND_LIST,
            track_select_gp::SCENE.trim_end_matches(".idf"),
            "Menu Trigger Left",
            "Menu Trigger Right",
            "left_page_secondary_big_icon",
        ] {
            assert!(text.contains(want), "{rel}: {want}");
        }
        let pages = tpl.find_mut("track_tab_bar.weather_selector.pages").unwrap();
        assert_eq!(prop_of(pages, "handleInput"), off, "{rel}: LT/RT drive the tabs");
        let rows = tpl.find_mut("content.track_list.rounds_list").unwrap().clone();
        let mut rounds = 0;
        for entry in rows.slot(node::CHILDREN).unwrap() {
            if !entry.is_node() || entry.type_code() != "UILE" {
                continue;
            }
            rounds += 1;
            let content = entry.child("content").unwrap();
            let row_text = node::canonical(content);
            for want in [
                format!("{}{}", track_select_gp::CONTEXTUAL, track_select::LENGTH),
                format!("{}{}\"", track_select_gp::CONTEXTUAL, track_select::CIRCUIT),
                "circuit_empty".to_owned(),
                track_select::LENGTH_TEXT.to_owned(),
            ] {
                assert!(row_text.contains(&want), "{rel}: {} has {want}", entry.name());
            }
            for gone in [
                "circuit_title",
                "selected_track.circuit",
                "selected_track.base_track",
            ] {
                assert!(
                    !row_text.contains(gone),
                    "{rel}: {} reads no {gone}",
                    entry.name()
                );
            }
            let toggle = content.child("track_toggle").unwrap();
            assert!(
                node::canonical(toggle).contains("\"track_list\""),
                "{rel}: the toggle keeps track_list"
            );
            assert!(
                content.child(track_select_gp::LENGTH).is_ok(),
                "{rel}: {}",
                entry.name()
            );
        }
        assert!(rounds >= 16, "{rel}: {rounds} rows");
        let flags = tpl.find_mut("content.flags_list.list").unwrap();
        assert!(
            node::canonical(flags).contains(track_select_gp::ROUND_LIST),
            "{rel}: the flags follow the round's list"
        );
        let file = ErpFile::open(&dst).unwrap();
        for name in [
            track_select_gp::SCENE,
            track_select_gp::STACK,
            track_select_gp::PILL,
        ] {
            assert!(file.erp.find(name).is_ok(), "{rel} has {name}");
        }
        let names = track_select::names_with_shared(
            &|r: &str| if r == ui_file(rel) { dst.clone() } else { input(r) },
            rel,
        )
        .unwrap();
        let src = input(&ui_file(rel));
        let stock_names = track_select::names_with_shared(&input, rel).unwrap();
        let mut absent_in_stock = BTreeSet::new();
        for name in [
            track_select_gp::STOCK_SCENE,
            track_select::STACK,
            track_select::PILL,
            track_select::HEADER,
        ] {
            let refs = hub::references(&read_frag(&src, name, 0).unwrap());
            absent_in_stock.extend(refs.into_iter().filter(|r| !hub::resolves(&stock_names, r)));
        }
        let tt_src = input(&ui_file(track_select::ARCHIVES[0]));
        let tt_names = track_select::names_with_shared(&input, track_select::ARCHIVES[0]).unwrap();
        let tt_refs = hub::references(&read_frag(&tt_src, track_select::SCENE, 0).unwrap());
        absent_in_stock.extend(tt_refs.into_iter().filter(|r| !hub::resolves(&tt_names, r)));
        for name in [
            track_select_gp::SCENE,
            track_select_gp::STACK,
            track_select_gp::PILL,
        ] {
            for r in hub::references(&read_frag(&dst, name, 0).unwrap()) {
                assert!(
                    absent_in_stock.contains(&r) || hub::resolves(&names, &r),
                    "{rel}: {name} uses {r}, which isn't there"
                );
            }
        }
        let scene = Pkg::parse(&read_frag(&dst, track_select_gp::SCENE, 0).unwrap()).unwrap();
        let root = era::first_root(&scene).unwrap();
        let panel = track_select::local(
            root,
            &[
                "transition_holder",
                "transition_holder_content_left_right",
                "transition_holder_tab",
                "button_bg_scaler",
            ],
        )
        .unwrap();
        let right = panel.0 + idf::position(idf::expect(root, "point_tr").unwrap()).unwrap()[0];
        for name in [track_select::TAB_SCENE, "track_tab_empty_label"] {
            let e = idf::expect(root, name).unwrap();
            let (x, y) = (idf::position(e).unwrap()[0], idf::position(e).unwrap()[1]);
            assert!(
                x > panel.0 + 2.0 && x < right - 2.0,
                "{rel}: {name} at x {x:.2} is right of ROUND and TRACK"
            );
            assert!(
                y < panel.1 && y > panel.1 - 0.4,
                "{rel}: {name} at y {y:.2} is in the panel's header row"
            );
        }
        let stack = idf::expect(root, "custom_track_select_stack").unwrap();
        assert_eq!(
            idf::param_str(stack, "fileRef"),
            Some(track_select_gp::STACK),
            "{rel}"
        );
        let pill = Pkg::parse(&read_frag(&dst, track_select_gp::PILL, 0).unwrap()).unwrap();
        let root = era::first_root(&pill).unwrap();
        let x = |name: &str| idf::position(idf::expect(root, name).unwrap()).unwrap_or_default()[0];
        let origin = track_select::row_origin(root).unwrap();
        let length = origin + x(track_select::LENGTH_TEXT);
        assert!(
            (length - 6.3).abs() < 0.02,
            "{rel}: the length sits at {length:.2}"
        );
        assert!(
            length + 1.3 < origin + x("toggles"),
            "{rel}: the length ends before the arrows"
        );
        assert!(
            (origin + x("round_stacker") - 0.10).abs() < 0.02,
            "{rel}: the round column stays"
        );
    }
    let mut again = Vec::new();
    for rel in track_select_gp::ARCHIVES {
        let edit =
            track_select_gp::edit(&|r: &str| out.join(r), &none, rel, &mut again, &mut warnings).unwrap();
        assert!(edit.is_none(), "{rel}: the tabs are added once");
    }
    std::fs::remove_dir_all(&out).ok();
}

fn rows(n: usize, distinct: bool) -> Pkg {
    use swofty_formats::pkg::{Arr, Obj, Val};
    let row = |i: usize| {
        let v = if distinct { i as u32 } else { 7 };
        Node::Obj(Obj::new(vec![(Val::str("type"), Node::Val(Val::u32(v)))]))
    };
    Pkg {
        name: *b"rows",
        root: Node::Obj(Obj::new(vec![(
            Val::str("Rows"),
            Node::Arr(Arr::new((0..n).map(row).collect())),
        )])),
        vca: Vec::new(),
        layout: None,
    }
}

#[test]
fn a_menu_edit_that_unshares_a_ui_file_over_the_limit_writes_it_shared_again() {
    let root = std::env::temp_dir().join(format!("swofty-ui-limit-shared-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let big = rows(400_000, false);
    let shared = big.to_bytes_shared().unwrap();
    assert!(big.to_bytes().unwrap().len() > crate::hud::walk::PKG_LIMIT);
    let src = write(&root, "a.erp", vec![resource(mfd::TEMPLATES, "UIDF", &[&shared])]);
    let dst = root.join("out/a.erp");
    let patch: Patch = Box::new(|d: &[u8]| node::edit(d, |_| Ok(())));
    write_archive(
        &src,
        &dst,
        vec![(mfd::TEMPLATES, 0, patch)],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    let out = read_frag(&dst, mfd::TEMPLATES, 0).unwrap();
    assert!(out.len() <= crate::hud::walk::PKG_LIMIT, "{}", out.len());
    assert_eq!(out, shared);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_menu_edit_that_leaves_a_ui_file_over_the_limit_even_shared_is_refused() {
    let root = std::env::temp_dir().join(format!("swofty-ui-limit-refused-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let big = rows(400_000, true);
    assert!(big.to_bytes_shared().unwrap().len() > crate::hud::walk::PKG_LIMIT);
    let src = write(&root, "a.erp", vec![resource(mfd::TEMPLATES, "UIDF", &[&ui()])]);
    let dst = root.join("out/a.erp");
    let bytes = big.to_bytes().unwrap();
    let patch: Patch = Box::new(move |_: &[u8]| Ok(bytes));
    let e = write_archive(
        &src,
        &dst,
        vec![(mfd::TEMPLATES, 0, patch)],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("health warning screen"), "{e}");
    assert!(e.contains(mfd::TEMPLATES), "{e}");
    assert!(!dst.exists());
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_menu_edit_under_the_limit_is_written_as_it_is() {
    let root = std::env::temp_dir().join(format!("swofty-ui-limit-under-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let small = rows(1_000, false);
    let src = write(&root, "a.erp", vec![resource(mfd::TEMPLATES, "UIDF", &[&ui()])]);
    let dst = root.join("out/a.erp");
    let bytes = small.to_bytes().unwrap();
    let want = bytes.clone();
    let patch: Patch = Box::new(move |_: &[u8]| Ok(bytes));
    write_archive(
        &src,
        &dst,
        vec![(mfd::TEMPLATES, 0, patch)],
        Vec::new(),
        &ArchiveWriter::new(&Packer::default()),
    )
    .unwrap();
    assert_eq!(read_frag(&dst, mfd::TEMPLATES, 0).unwrap(), want);
    std::fs::remove_dir_all(&root).ok();
}

/// Every file under `dir`, by its path there.
fn files_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(at) = left.pop() {
        for e in std::fs::read_dir(&at).unwrap().flatten() {
            match e.file_type().unwrap().is_dir() {
                true => left.push(e.path()),
                false => {
                    let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().into_owned();
                    found.insert(rel, std::fs::read(e.path()).unwrap());
                }
            }
        }
    }
    found
}

/// An archive another addon changed is read from the build's own folder and written there again, so a part that
/// read it while another writes it, or read it before instead of after, would show here.
#[test]
#[ignore = "needs SWOFTY_STOCK_DATA, the launcher data folder that holds the game's baseline"]
fn menus_built_over_their_own_files_come_out_the_same_on_one_thread_and_on_several() {
    let stock = stock_input();
    let mut settings = setup_settings();
    let addon = &mut settings.addons[0];
    for o in &mut addon.options {
        o.hidden = false;
        o.in_session = true;
        o.binds = crate::manifest::Binds::Native;
    }
    addon.hub_tab = Some(crate::manifest::HubTab {
        name: "progressive".into(),
        title: "Progressive Settings".into(),
        options: vec!["rnd_mode".into(), "team_moves".into()],
        data_group: "f1_career_progressive".into(),
    });
    addon.mfd = Some(
        serde_json::from_value(serde_json::json!({"title": "Progressive", "rows": ["show_hud"]})).unwrap(),
    );
    addon.pit_info = true;
    settings.tile_images = vec!["home".into()];
    let root = std::env::temp_dir().join(format!("swofty-menus-in-place-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let rels: BTreeSet<&str> = inputs().collect();
    let unlisted = std::sync::Mutex::new(BTreeSet::new());
    let made = |name: &str, threads: usize| {
        let out = root.join(name);
        for rel in &rels {
            let at = out.join(ui_file(rel));
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::copy(stock(&ui_file(rel)), at).unwrap();
        }
        AT_ONCE.set(Some(threads));
        let built = build(
            &settings,
            &|rel| match rels.iter().any(|own| ui_file(own) == rel) {
                true => out.join(rel),
                false => {
                    unlisted.lock().unwrap().insert(rel.to_owned());
                    stock(rel)
                }
            },
            &|_, _| None,
            &out,
            true,
            &ArchiveWriter::new(&Packer::default()),
        );
        AT_ONCE.set(None);
        let built = built.unwrap();
        let listed: Vec<String> = built.erps.into_keys().chain(built.screens.into_keys()).collect();
        let files = files_in(&out);
        std::fs::remove_dir_all(&out).ok();
        (files, listed, built.strings, built.lines, built.warnings)
    };
    let one = made("one", 1);
    for part in [
        "pause menu",
        "hub tab",
        "ADDONS MFD page",
        "pit graphics",
        "tile images",
        "era picker",
    ] {
        assert!(
            one.3.iter().any(|l| l.contains(part)),
            "no {part} in {:#?} {:#?}",
            one.3,
            one.4
        );
    }
    for n in 0..4 {
        let several = made(&format!("several{n}"), 4);
        let changed: Vec<&String> = one
            .0
            .iter()
            .filter(|(rel, data)| several.0.get(*rel) != Some(data))
            .map(|(rel, _)| rel)
            .collect();
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(several.0.len(), one.0.len());
        assert_eq!((several.1, several.2), (one.1.clone(), one.2.clone()));
        assert_eq!((several.3, several.4), (one.3.clone(), one.4.clone()));
    }
    let unlisted = unlisted.into_inner().unwrap();
    assert!(unlisted.is_empty(), "`inputs` lacks {unlisted:?}");
    std::fs::remove_dir_all(&root).ok();
}

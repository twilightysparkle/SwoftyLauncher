use swofty_formats::erp::ErpFile;

use super::archives::install_ops;
use super::*;

const PAINT: &str = "shader_package_2025/vehicle_metallic_paint.nefx2.sm51.erp";
const SHADER: &str = "eaid://shader_package/vehicle_paint_v2/vehicle_metallic_paint.nefx2";
const LIVERY: &str = "eaid://f1_2026_vehicle_package/teams/audi/livery.tif.image";
const KIND: &str = "GfxNeFxResource";
const GAMES: u8 = 1;
const MODS: u8 = 7;

/// A game with one shader archive and a mod that puts that archive whole.
struct Rig {
    root: PathBuf,
    game: Game,
    store: Store,
}

impl Drop for Rig {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

impl Rig {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("swofty-build-shaders-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        let dir = root.join("game");
        std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
        std::fs::create_dir_all(dir.join("shader_package_2025")).unwrap();
        std::fs::write(dir.join(crate::GAME_EXE), "exe").unwrap();
        std::fs::write(dir.join(GVDB), Gvdb::default().to_bytes()).unwrap();
        std::fs::write(dir.join(PAINT), archive_of(KIND, &[SHADER], GAMES)).unwrap();
        let game = Game {
            identity: Identity::detect(&dir, Some(1)).unwrap(),
            dir,
            user_reg: None,
        };
        let store = Store::new(root.join("data"));
        Self { root, game, store }
    }

    /// Installs the mod with `bytes` as its copy of the archive, as the importer makes it when `imported`.
    fn put(&self, imported: bool, bytes: Vec<u8>) {
        let src = self.root.join("src/mod.audi");
        std::fs::create_dir_all(&src).unwrap();
        let origin = match imported {
            true => r#""origin": { "tool": "teamsimplified.mods", "file": "Audi.zip" },"#,
            false => "",
        };
        std::fs::write(
            src.join("swofty.json"),
            format!(
                r#"{{ "schema_version": 1, "id": "mod.audi", "name": "Audi", "version": "1.0.0", "author": "t", {origin}
                     "compat": {{ "game": "f1_25" }}, "operations": {{ "assets": ["ops.json"] }} }}"#
            ),
        )
        .unwrap();
        std::fs::write(
            src.join("ops.json"),
            format!(
                r#"{{ "schema_version": 1, "ops": [{{"op":"file.put","source":"paint.erp","target":"{PAINT}"}}] }}"#
            ),
        )
        .unwrap();
        std::fs::write(src.join("paint.erp"), bytes).unwrap();
        self.store.install_addon(&src).unwrap();
        self.store
            .update_profile("default", |p| p.set_enabled("mod.audi", true))
            .unwrap();
    }

    fn build(&self) -> Built {
        build(&self.store, "default", &self.game).unwrap()
    }

    fn mods_file(&self) -> PathBuf {
        self.store.addon_dir("mod.audi").join("paint.erp")
    }
}

fn line(built: &Built) -> &str {
    let mut lines = built.lines.iter().filter(|l| l.starts_with("shader archive: "));
    let line = lines.next().expect("a line on the shader archive");
    assert_eq!(lines.next(), None, "one line per archive");
    line
}

fn warned(built: &Built) -> bool {
    built
        .warnings
        .iter()
        .any(|w| w.starts_with(&format!("Audi: {PAINT} has another shader")))
}

/// Each resource of the archive at `path` with the byte it holds.
fn held(path: &Path) -> Vec<(String, u8)> {
    let file = ErpFile::open(path).unwrap();
    file.erp
        .resources
        .iter()
        .map(|r| {
            let data = file.load(r).unwrap().fragments[0].data().unwrap();
            (r.name.clone(), data[0])
        })
        .collect()
}

#[test]
fn a_mod_without_the_game_s_shader_gets_it_from_the_game_s_copy() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("missing");
    rig.put(true, archive_of("Material", &[LIVERY], MODS));
    let built = rig.build();
    assert_eq!(
        held(&built.plan.data[PAINT]),
        [(SHADER.to_owned(), GAMES), (LIVERY.to_owned(), MODS)]
    );
    assert_eq!(
        line(&built),
        format!(
            "shader archive: {PAINT}: mod.audi puts the whole file with 1 resource(s); it lacks the game's shader {SHADER}; \
             1 resource(s) it lacks kept from the game's copy"
        )
    );
    assert!(!warned(&built));
    assert_eq!(held(&rig.mods_file()), [(LIVERY.to_owned(), MODS)]);
    assert_eq!(held(&rig.game.dir.join(PAINT)), [(SHADER.to_owned(), GAMES)]);
}

#[test]
fn a_mod_with_the_game_s_shader_is_placed_as_it_is() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("same");
    rig.put(true, archive_of(KIND, &[SHADER, LIVERY], GAMES));
    let built = rig.build();
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert_eq!(
        line(&built),
        format!(
            "shader archive: {PAINT}: mod.audi puts the whole file with 2 resource(s); it carries the game's shader; nothing \
             to add"
        )
    );
    assert!(!warned(&built));
}

#[test]
fn a_mod_with_another_shader_keeps_it_and_the_build_warns() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("differs");
    rig.put(true, archive_of(KIND, &[SHADER], MODS));
    let built = rig.build();
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert_eq!(held(&built.plan.data[PAINT]), [(SHADER.to_owned(), MODS)]);
    assert!(line(&built).contains("isn't the installed game's, the mod's is used; nothing to add"));
    assert!(warned(&built), "{:?}", built.warnings);
}

#[test]
fn an_archive_that_cannot_be_merged_is_placed_as_the_mod_has_it() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("failed");
    let mut other_format = archive_of(KIND, &[SHADER], GAMES);
    std::fs::write(rig.game.dir.join(PAINT), b"not an archive").unwrap();
    rig.put(true, archive_of("Material", &[LIVERY], MODS));
    let built = rig.build();
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert!(line(&built).contains("not compared, left as it is: "));

    let mut erp = swofty_formats::erp::Erp::parse(&other_format).unwrap();
    erp.version = 4;
    erp.header[4..8].copy_from_slice(&4u32.to_le_bytes());
    for r in &mut erp.resources {
        r.unk = vec![0; 6];
    }
    other_format = erp.to_bytes().unwrap();
    std::fs::write(rig.game.dir.join(PAINT), other_format).unwrap();
    let built = rig.build();
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert!(
        line(&built).ends_with("not added, left as it is: the mod's archive has format 3, the game's 4"),
        "{}",
        line(&built)
    );
}

#[test]
fn switched_off_in_config_json_the_mod_s_file_is_placed_and_the_line_stays() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("off");
    rig.put(true, archive_of("Material", &[LIVERY], MODS));
    let merged = rig.build();
    assert_ne!(merged.plan.data[PAINT], rig.mods_file());
    let mut config = rig.store.config();
    config.launch.env.insert("SWOFTY_SHADER_MERGE".into(), "0".into());
    rig.store.save_config(&config).unwrap();
    let built = rig.build();
    assert!(!built.reused, "the switch asks for a new build");
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert!(line(&built).ends_with("1 resource(s) it lacks not added, SWOFTY_SHADER_MERGE=0"));
}

#[test]
fn an_addon_no_importer_made_replaces_the_archive_whole() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("own");
    rig.put(false, archive_of("Material", &[LIVERY], MODS));
    let built = rig.build();
    assert_eq!(built.plan.data[PAINT], rig.mods_file());
    assert!(!built.lines.iter().any(|l| l.starts_with("shader archive: ")));
}

#[test]
fn an_archive_the_game_folder_gets_back_is_merged_on_the_next_build() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("back");
    let game = rig.game.dir.join(PAINT);
    let bytes = std::fs::read(&game).unwrap();
    std::fs::remove_file(&game).unwrap();
    rig.put(true, archive_of("Material", &[LIVERY], MODS));
    let built = rig.build();
    assert_eq!(built.plan.added[PAINT], rig.mods_file());
    assert!(line(&built).contains("the game folder has no copy to compare it with"));
    std::fs::write(&game, bytes).unwrap();
    let built = rig.build();
    assert_eq!(held(&built.plan.data[PAINT]).len(), 2);
}

#[test]
fn a_later_addon_s_change_applies_to_the_merged_archive() {
    if loader_dir().is_some() {
        return;
    }
    let rig = Rig::new("later");
    rig.put(true, archive_of("Material", &[LIVERY], MODS));
    install_ops(
        &rig.store,
        &rig.root,
        "t.edit",
        "Edit",
        &format!(
            r#"{{"op":"erp.replace-resource","erp":"{PAINT}","resource":"{LIVERY}","fragment":0,"source":"x.bin"}}"#
        ),
        &[("x.bin", vec![9])],
    );
    let built = rig.build();
    assert_eq!(
        held(&built.plan.data[PAINT]),
        [(SHADER.to_owned(), GAMES), (LIVERY.to_owned(), 9)]
    );
}

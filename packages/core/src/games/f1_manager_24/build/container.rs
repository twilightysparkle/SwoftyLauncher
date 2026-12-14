//! The generated container: `zzzz_swofty_P.utoc`/`.ucas` for the packages a build changes or makes, such as the
//! merged Volta, with the generated pak as its companion holding the loose UI files.

use std::path::{Path, PathBuf};

use swofty_formats::unreal::iostore::{ContainerWriter, StoreEntry};
use swofty_formats::unreal::pak::PakWriter;

use super::GENERATED;
use crate::Result;

/// A cooked package for the generated container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Below the mount root, such as `F1Manager24/Content/Database/Volta.uasset`.
    pub path: String,
    pub data: Vec<u8>,
    /// Its store entry. A changed stock package keeps the stock one ([`super::stock::Stock::store_entry`]), and so
    /// does a copy under another name, such as a level copied to a free track slot. `None` works it out from the
    /// package alone, which holds only for a package that imports no other packages.
    pub store: Option<StoreEntry>,
}

/// Writes `packages` and the companion `pak` into `dir` as the generated set; gives the files written.
pub fn write(dir: &Path, packages: &[Package], pak: &PakWriter) -> Result<Vec<PathBuf>> {
    let mut writer = ContainerWriter::new(GENERATED);
    for p in packages {
        match &p.store {
            Some(store) => writer.add_package(&p.path, p.data.clone(), store.clone())?,
            None => writer.add_standalone_package(&p.path, p.data.clone())?,
        };
    }
    let [utoc, ucas, pak] = writer.write_set(dir, pak)?;
    Ok(vec![pak, utoc, ucas])
}

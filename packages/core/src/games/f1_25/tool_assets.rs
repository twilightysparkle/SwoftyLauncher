//! Read-only stock F1 25 asset inspection for editors.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use swofty_formats::{erp::ErpFile, texture};

use crate::install::Game;
use crate::tools::{archive, invalid, nonce};
use crate::{Result, io_err};

const GROUPS: &str = "2025_asset_groups";
const MAX_ASSET: u64 = 512 * 1024 * 1024;
const MAX_FRAGMENT: u64 = 128 * 1024 * 1024;

pub fn archives(game: &Game, prefix: Option<&str>) -> Result<Vec<String>> {
    let mut names = Vec::new();
    walk(&game.dir, GROUPS, &mut names)?;
    names.retain(|name| prefix.is_none_or(|prefix| name.starts_with(prefix)));
    names.sort();
    Ok(names)
}

fn walk(root: &Path, rel: &str, out: &mut Vec<String>) -> Result<()> {
    let path = root.join(rel);
    for entry in fs::read_dir(&path).map_err(io_err(&path))? {
        let entry = entry.map_err(io_err(&path))?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| archive::safe_component(name)) else {
            continue;
        };
        let child = format!("{rel}/{name}");
        let kind = entry.file_type().map_err(io_err(entry.path()))?;
        if kind.is_dir() {
            walk(root, &child, out)?;
        } else if kind.is_file() && name.ends_with(".erp") && crate::erp::is_archive_name(name) {
            out.push(child);
        }
    }
    Ok(())
}

fn erp(data: &Path, game: &Game, rel: &str) -> Result<ErpFile> {
    let relative = archive::relative(rel)?;
    if !rel.starts_with("2025_asset_groups/")
        || relative.extension().and_then(|ext| ext.to_str()) != Some("erp")
    {
        return Err(invalid("expected an .erp path under 2025_asset_groups"));
    }
    Ok(ErpFile::open(&original(data, game, rel)?)?)
}

fn original(data: &Path, game: &Game, rel: &str) -> Result<PathBuf> {
    let source = crate::build::original(data, game, rel);
    let path = fs::canonicalize(&source).map_err(io_err(&source))?;
    let in_root = |root: &Path| fs::canonicalize(root).is_ok_and(|root| path.starts_with(root));
    if !in_root(&game.dir) && !in_root(&data.join("baseline/objects")) {
        return Err(invalid("the asset path resolves outside the game and baseline"));
    }
    Ok(path)
}

pub fn export(data: &Path, game: &Game, workspace: &Path, rel: &str) -> Result<Value> {
    let path = archive::relative(rel)?;
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default();
    if rel != crate::build::GVDB
        && !(rel.starts_with("2025_asset_groups/") && matches!(ext, "erp" | "mipmaps" | "stream"))
    {
        return Err(invalid(
            "expected the stock game database or an ERP, mipmaps or stream file under 2025_asset_groups",
        ));
    }
    let source = original(data, game, rel)?;
    let file = File::open(&source).map_err(io_err(&source))?;
    let meta = file.metadata().map_err(io_err(&source))?;
    if !meta.is_file() || meta.len() > MAX_ASSET {
        return Err(invalid(
            "stock asset export needs a regular file of at most 512 MiB",
        ));
    }
    let (dest, rel) = out(workspace, ext)?;
    let mut output = File::create(&dest).map_err(io_err(&dest))?;
    let copied = io::copy(&mut file.take(MAX_ASSET + 1), &mut output);
    drop(output);
    match copied {
        Ok(size) if size <= MAX_ASSET => Ok(json!({"file": rel, "size": size})),
        result => {
            fs::remove_file(&dest).ok();
            Err(result
                .err()
                .map(io_err(&dest))
                .unwrap_or_else(|| invalid("stock asset export exceeds 512 MiB")))
        }
    }
}

pub fn resources(
    data: &Path,
    game: &Game,
    rel: &str,
    filter: Option<&str>,
    offset: usize,
    limit: usize,
) -> Result<Value> {
    let archive = erp(data, game, rel)?;
    let mut resources = archive
        .erp
        .resources
        .iter()
        .filter(|r| filter.is_none_or(|filter| r.name.contains(filter)))
        .skip(offset);
    let items: Vec<_> = resources.by_ref().take(limit).map(|r| json!({
        "name": r.name, "kind": r.kind(),
        "fragments": r.fragments.iter().map(|f| json!({"name": f.name(), "size": f.size, "compression": f.compression})).collect::<Vec<_>>(),
    })).collect();
    Ok(json!({"items": items, "next_offset": resources.next().map(|_| offset + items.len())}))
}

fn out(workspace: &Path, ext: &str) -> Result<(PathBuf, PathBuf)> {
    let rel = PathBuf::from(format!("imports/{}.{ext}", nonce()?));
    Ok((workspace.join(&rel), rel))
}

pub fn fragment(
    data: &Path,
    game: &Game,
    workspace: &Path,
    rel: &str,
    resource: &str,
    index: usize,
) -> Result<Value> {
    let archive = erp(data, game, rel)?;
    let entry = archive.erp.find(resource)?;
    let header = entry
        .fragments
        .get(index)
        .ok_or_else(|| invalid("fragment index is out of range"))?;
    if header.size > MAX_FRAGMENT
        || entry
            .fragments
            .iter()
            .any(|f| f.packed().is_some_and(|size| size > MAX_FRAGMENT))
    {
        return Err(invalid("resource exceeds the export size limit"));
    }
    let bytes = archive.load(entry)?.fragments[index].data()?;
    let (dest, rel) = out(workspace, "bin")?;
    fs::write(&dest, &bytes).map_err(io_err(&dest))?;
    Ok(json!({"file": rel, "size": bytes.len()}))
}

pub fn texture_png(data: &Path, game: &Game, workspace: &Path, rel: &str, resource: &str) -> Result<Value> {
    let archive = erp(data, game, rel)?;
    let entry = archive.erp.find(resource)?;
    if entry.kind() != "GfxSurfaceRes"
        || entry
            .fragments
            .iter()
            .any(|f| f.size > MAX_FRAGMENT || f.packed().is_some_and(|n| n > MAX_FRAGMENT))
    {
        return Err(invalid("resource is not a supported texture"));
    }
    let resource = archive.load(entry)?;
    let header = texture::header(&resource)?;
    if u64::from(header.width) * u64::from(header.height) > 16_777_216 {
        return Err(invalid("texture exceeds 16 megapixels"));
    }
    let image = texture::decode(&resource)?;
    let (dest, rel) = out(workspace, "png")?;
    let file = File::create(&dest).map_err(io_err(&dest))?;
    let mut writer = std::io::BufWriter::new(file);
    {
        let mut encoder = png::Encoder::new(&mut writer, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        let mut frame = encoder.write_header().map_err(|e| invalid(e.to_string()))?;
        frame
            .write_image_data(&image.rgba)
            .map_err(|e| invalid(e.to_string()))?;
        frame.finish().map_err(|e| invalid(e.to_string()))?;
    }
    writer.flush().map_err(io_err(&dest))?;
    Ok(
        json!({"file": rel, "width": header.width, "height": header.height, "format": header.format,
        "levels": header.levels, "layers": header.layers}),
    )
}

/// Checks the operations after the normal compiler has expanded their templates.
pub(crate) fn check_operations(ops: &[crate::asset::AssetOp]) -> Result<()> {
    use crate::asset::{AssetOp, FileOp, Root};
    use crate::ops::ErpOp;

    for op in ops {
        for source in op.sources() {
            if source.root != Root::Addon {
                return Err(invalid("Tool operation sources must be inside the export"));
            }
            archive::relative(source.path.trim_end_matches('/'))?;
        }
        match op {
            AssetOp::File(FileOp::Put { target, .. }) => {
                archive::relative(target)?;
                let data_file = target.starts_with("2025_asset_groups/")
                    && [".erp", ".mipmaps", ".stream"]
                        .iter()
                        .any(|ext| target.ends_with(ext));
                if !data_file {
                    return Err(invalid(format!(
                        "Tool file.put target {target:?} must be an ERP, mipmaps or stream file under 2025_asset_groups"
                    )));
                }
            }
            AssetOp::Erp(erp) => {
                for path in crate::erp::reads(erp) {
                    archive::relative(path)?;
                    if !path.starts_with("2025_asset_groups/") || !path.ends_with(".erp") {
                        return Err(invalid(format!(
                            "Tool ERP operation target {path:?} must be an .erp under 2025_asset_groups"
                        )));
                    }
                }
                if let ErpOp::AddMipmaps { target, .. } = erp {
                    archive::relative(target.trim_end_matches('/'))?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_not_offered_an_apple_double_file() {
        let dir = std::env::temp_dir().join(format!("swofty-tool-assets-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join(GROUPS)).unwrap();
        for name in ["ferrari.erp", "._ferrari.erp"] {
            std::fs::write(dir.join(GROUPS).join(name), b"").unwrap();
        }
        let mut found = Vec::new();
        walk(&dir, GROUPS, &mut found).unwrap();
        assert_eq!(found, [format!("{GROUPS}/ferrari.erp")]);
        std::fs::remove_dir_all(&dir).ok();
    }
}

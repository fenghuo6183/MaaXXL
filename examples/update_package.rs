//! Prepare one update channel locally. Never publishes or uploads.
use maa_xxl::{
    resources,
    updates::{resources_manifest, Channel, ResourcePack},
};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let usage = "update_package resources <output-dir> | program <output-dir> <exe>";
    let kind = args.next().ok_or(usage)?;
    let out = PathBuf::from(args.next().ok_or(usage)?);
    if kind == "resources" {
        if args.next().is_some() {
            return Err(usage.into());
        }
        if out.exists() && !out.is_dir() {
            return Err("输出路径不是目录。".into());
        }
        let version = resources::RELEASE_VERSION;
        let mut files = Vec::new();
        let mut packs = Vec::new();
        for (id, name) in resources::PACK_IDS {
            let data = resources::bundle_pack(id, version)?;
            let file = format!("MaaXXL-resources-{id}.zip");
            packs.push(ResourcePack::new(id, name, version, &file, &data)?);
            files.push((file, data));
        }
        let manifest = resources_manifest(&packs)?;
        let index = out.join(Channel::Resources.manifest_name());
        if index.exists() || files.iter().any(|(file, _)| out.join(file).exists()) {
            return Err("输出目录已有同名文件，请指定新目录。".into());
        }
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        for (file, data) in &files {
            fs::write(out.join(file), data).map_err(|e| e.to_string())?;
        }
        fs::write(&index, manifest).map_err(|e| e.to_string())?;
        for (file, _) in &files {
            println!("{} v{version}", out.join(file).display());
        }
        println!("{} v{version}", index.display());
        return Ok(());
    }
    let (channel, version, data) = if kind == "program" {
        let exe = args.next().ok_or(usage)?;
        (
            Channel::Program,
            env!("CARGO_PKG_VERSION"),
            fs::read(exe).map_err(|e| e.to_string())?,
        )
    } else {
        return Err(usage.into());
    };
    if args.next().is_some() {
        return Err(usage.into());
    }
    let manifest = channel.manifest(version, &data)?;
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let package = out.join(channel.filename());
    let index = out.join(channel.manifest_name());
    if package.exists() || index.exists() {
        return Err("输出目录已有同名文件，请指定新目录。".into());
    }
    fs::write(&package, data).map_err(|e| e.to_string())?;
    fs::write(&index, manifest).map_err(|e| e.to_string())?;
    println!("{} v{version}\n{}", package.display(), index.display());
    Ok(())
}

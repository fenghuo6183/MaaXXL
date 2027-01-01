//! Prepare one update channel locally. Never publishes or uploads.
use maa_xxl::{resources, updates::Channel};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let usage = "update_package resources <output-dir> | program <output-dir> <exe>";
    let kind = args.next().ok_or(usage)?;
    let out = PathBuf::from(args.next().ok_or(usage)?);
    let (channel, version, data) = if kind == "resources" {
        (
            Channel::Resources,
            resources::RELEASE_VERSION,
            resources::bundle(resources::RELEASE_VERSION)?,
        )
    } else if kind == "program" {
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

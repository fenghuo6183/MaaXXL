use maa_xxl::updates::{Channel, Check};

#[test]
fn checks_each_channel_against_its_own_version_without_guessing() {
    let app = br#"{"kind":"program","version":"0.10.0","size":1000,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
    let res = br#"{"kind":"resources","version":"1.0.1","size":500,"sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}"#;
    assert!(matches!(
        Channel::Program.check("0.9.9", Some(app)),
        Ok(Check::Available(_))
    ));
    let Ok(Check::Current(current)) = Channel::Resources.check("1.0.2", Some(res)) else {
        panic!("expected the remote version to be reported as current");
    };
    assert_eq!(current.version(), "1.0.1");
    assert!(Channel::Resources.check("0.9.0", Some(app)).is_err());
    assert!(Channel::Program.check("0.9.0", Some(res)).is_err());
    assert!(matches!(
        Channel::Resources.check("1.0.0", None),
        Ok(Check::Unpublished)
    ));
}

#[test]
fn published_resource_pack_is_offered_as_an_update_over_builtin_templates() {
    use maa_xxl::resources;
    let builtin = semver::Version::parse(resources::BUILTIN_VERSION).unwrap();
    let release = semver::Version::parse(resources::RELEASE_VERSION).unwrap();
    assert!(release > builtin);
    let pack = resources::bundle(resources::RELEASE_VERSION).unwrap();
    let manifest = Channel::Resources
        .manifest(resources::RELEASE_VERSION, &pack)
        .unwrap();
    let check = Channel::Resources
        .check(resources::BUILTIN_VERSION, Some(&manifest))
        .unwrap();
    assert!(matches!(check, Check::Available(pkg) if pkg.version() == resources::RELEASE_VERSION));
}

#[test]
fn resources_stay_staged_until_restart_and_can_be_restored() {
    use maa_xxl::resources::{self, Resources};
    let dir = std::env::temp_dir().join(format!("maaxxl-updates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let active = Resources::load(&dir);
    assert_eq!(active.version(), resources::BUILTIN_VERSION);
    let next = resources::bundle("9.9.9").unwrap();
    resources::install(&dir, &next, "9.9.9").unwrap();
    assert_eq!(active.version(), resources::BUILTIN_VERSION);
    let loaded = Resources::load(&dir);
    assert_eq!(loaded.version(), "9.9.9");
    assert!(resources::install(&dir, b"not a zip", "10.0.0").is_err());
    assert!(resources::install(&dir, &next, "9.9.9").is_err());
    assert_eq!(Resources::load(&dir).version(), "9.9.9");
    resources::restore(&dir).unwrap();
    assert_eq!(Resources::load(&dir).version(), resources::BUILTIN_VERSION);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn program_updates_require_matching_bytes_and_never_replace_the_old_app_or_resources() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("maaxxl-program-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("MaaXXL.exe"), b"original").unwrap();
    fs::write(dir.join("resources.zip"), b"resources").unwrap();
    let bytes = fs::read(env!("CARGO_BIN_EXE_maa-xxl")).unwrap();
    let meta = Channel::Program.manifest("1.1.0", &bytes).unwrap();
    let Check::Available(new) = Channel::Program.check("1.0.0", Some(&meta)).unwrap() else {
        panic!()
    };
    assert!(new.stage(&dir, b"not an executable").is_err());
    let path = new.stage(&dir, &bytes).unwrap();
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read(dir.join("MaaXXL.exe")).unwrap(), b"original");
    assert_eq!(fs::read(dir.join("resources.zip")).unwrap(), b"resources");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_updated_template_is_used_by_recognition_and_incompatible_crops_are_refused() {
    use maa_xxl::{adb::Frame, login, resources};
    use std::{
        fs,
        io::{Cursor, Read},
    };
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

    let dir = std::env::temp_dir().join(format!("maaxxl-template-{}", std::process::id()));
    let version = "9.8.7";
    let original = resources::bundle(version).unwrap();
    let replace = |extra_width| {
        let mut source = ZipArchive::new(Cursor::new(&original)).unwrap();
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..source.len() {
            let mut file = source.by_index(i).unwrap();
            let name = file.name().unwrap().into_owned();
            writer
                .start_file(
                    &name,
                    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
            if name == "login/lobby_market.png" {
                let mut data = Vec::new();
                file.read_to_end(&mut data).unwrap();
                let (w, h) = png::Decoder::new(&data[..])
                    .read_info()
                    .unwrap()
                    .info()
                    .size();
                let mut png = png::Encoder::new(&mut writer, w + extra_width, h);
                png.set_color(png::ColorType::Rgb);
                png.write_header()
                    .unwrap()
                    .write_image_data(&[245, 19, 239].repeat(((w + extra_width) * h) as usize))
                    .unwrap();
            } else {
                std::io::copy(&mut file, &mut writer).unwrap();
            }
        }
        writer.finish().unwrap().into_inner()
    };
    assert!(resources::install(&dir, &replace(1), version).is_err());
    assert!(resources::install(&dir, &original, "9.8.8").is_err());
    resources::install(&dir, &replace(0), version).unwrap();
    assert_eq!(resources::activate(Some(&dir)).version(), version);
    let frame = Frame {
        width: 1080,
        height: 1920,
        bgra: [239, 19, 245, 255].repeat(1080 * 1920),
    };
    assert!(login::lobby_ready(&frame));
    resources::restore(&dir).unwrap();
    assert!(
        login::lobby_ready(&frame),
        "running process must keep its snapshot"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_untrusted_manifest_fields_and_unsupported_versions() {
    for version in ["1", "2.0.0-rc.1", "2.0.0+test", "../2.0.0", "1.2.3.4"] {
        assert!(Channel::Resources.manifest(version, b"bytes").is_err());
    }
    let good = Channel::Resources.manifest("1.1.0", b"bytes").unwrap();
    let mut meta: serde_json::Value = serde_json::from_slice(&good).unwrap();
    for (key, value) in [
        ("size", serde_json::json!(0)),
        ("size", serde_json::json!(100_000_000)),
        ("sha256", serde_json::json!("invalid")),
        ("url", serde_json::json!("https://example.invalid/")),
    ] {
        let old = meta[key].take();
        meta[key] = value;
        assert!(Channel::Resources
            .check("1.0.0", Some(&serde_json::to_vec(&meta).unwrap()))
            .is_err());
        meta[key] = old;
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("maaxxl-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn resource_list_manifest_filters_each_pack_by_its_own_version_and_rejects_bad_lists() {
    use maa_xxl::{
        resources,
        updates::{resources_manifest, ResourcePack},
    };
    let guild = resources::bundle_pack("guild", "1.2.0").unwrap();
    let help = resources::bundle_pack("help", "1.1.0").unwrap();
    let guild_pack = ResourcePack::new(
        "guild",
        "公会模板",
        "1.2.0",
        "MaaXXL-resources-guild.zip",
        &guild,
    )
    .unwrap();
    let help_pack = ResourcePack::new(
        "help",
        "帮助模板",
        "1.1.0",
        "MaaXXL-resources-help.zip",
        &help,
    )
    .unwrap();
    let manifest = resources_manifest(&[guild_pack.clone(), help_pack.clone()]).unwrap();
    let check = Channel::Resources
        .check_with(Some(&manifest), &|pkg| match pkg.pack_id() {
            "guild" => "1.1.0".to_owned(),
            "help" => "1.2.0".to_owned(),
            _ => "1.0.0".to_owned(),
        })
        .unwrap();
    let Check::ResourceList {
        packages,
        available,
    } = check
    else {
        panic!("expected a resource list");
    };
    assert_eq!(packages.len(), 2);
    assert_eq!(available.len(), 1);
    assert_eq!(available[0].pack_id(), "guild");
    assert_eq!(available[0].version(), "1.2.0");
    assert_eq!(available[0].pack_name(), "公会模板");
    assert_eq!(available[0].asset_file(), "MaaXXL-resources-guild.zip");
    assert!(available[0].is_listed_resource());
    assert!(resources_manifest(&[guild_pack.clone(), guild_pack.clone()]).is_err());
    let mut meta: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    for key in ["id", "name", "version", "file", "size", "sha256"] {
        let old = meta["packs"][0]
            .as_object_mut()
            .unwrap()
            .remove(key)
            .unwrap();
        assert!(Channel::Resources
            .check("1.0.0", Some(&serde_json::to_vec(&meta).unwrap()))
            .is_err());
        meta["packs"][0][key] = old;
    }
    meta["packs"][0]["url"] = serde_json::json!("https://example.invalid/");
    assert!(Channel::Resources
        .check("1.0.0", Some(&serde_json::to_vec(&meta).unwrap()))
        .is_err());
}

#[test]
fn listed_packs_stage_to_pack_dir_and_partial_failures_keep_installed_packs() {
    use maa_xxl::{
        resources::{self, Resources},
        updates::{resources_manifest, ResourcePack},
    };
    let dir = temp_dir("multi-pack");
    let guild = resources::bundle_pack("guild", "9.9.9").unwrap();
    let help = resources::bundle_pack("help", "9.9.8").unwrap();
    let guild_pack = ResourcePack::new(
        "guild",
        "公会模板",
        "9.9.9",
        "MaaXXL-resources-guild.zip",
        &guild,
    )
    .unwrap();
    let help_pack = ResourcePack::new(
        "help",
        "帮助模板",
        "9.9.8",
        "MaaXXL-resources-help.zip",
        &help,
    )
    .unwrap();
    let manifest = resources_manifest(&[guild_pack.clone(), help_pack.clone()]).unwrap();
    let check = Channel::Resources.check("1.0.0", Some(&manifest)).unwrap();
    let partial = maa_xxl::updates::stage_available(&dir, check, |pkg| {
        if pkg.pack_id() == "help" {
            Err("模拟帮助包下载失败".to_owned())
        } else {
            Ok(guild.clone())
        }
    });
    assert_eq!(partial.total, 2);
    assert_eq!(partial.staged.len(), 1);
    assert_eq!(partial.staged[0].pack_id(), "guild");
    assert!(partial.error.is_some());
    assert!(dir.join("packs/guild-9.9.9.zip").is_file());
    assert!(!dir.join("packs/help-9.9.8.zip").exists());
    assert!(!dir.join("resources.zip").exists());
    let loaded = Resources::load(&dir);
    assert_eq!(loaded.pack_count(), 1);
    assert_eq!(loaded.pack_version("guild"), "9.9.9");
    assert_eq!(loaded.pack_version("help"), resources::BUILTIN_VERSION);
    assert_eq!(loaded.version(), "9.9.9");
    assert_eq!(loaded.warning(), None);
    assert!(resources::install_pack(&dir, &guild, &guild_pack).is_err());
    assert!(resources::install_pack(&dir, &guild, &help_pack).is_err());

    let next_help_manifest = resources_manifest(std::slice::from_ref(&help_pack)).unwrap();
    let Check::ResourceList { packages, .. } = Channel::Resources
        .check("1.0.0", Some(&next_help_manifest))
        .unwrap()
    else {
        panic!()
    };
    let one = maa_xxl::updates::stage_available(
        &dir,
        Check::ResourceList {
            packages: packages.clone(),
            available: packages,
        },
        |_| Ok(help.clone()),
    );
    assert_eq!(one.staged.len(), 1);
    assert!(one.error.is_none());
    let loaded = Resources::load(&dir);
    assert_eq!(loaded.pack_count(), 2);
    assert_eq!(loaded.pack_version("guild"), "9.9.9");
    assert_eq!(loaded.pack_version("help"), "9.9.8");
    assert_eq!(loaded.version(), "9.9.9");

    let guild_ten = resources::bundle_pack("guild", "10.0.0").unwrap();
    let guild_ten_pack = ResourcePack::new(
        "guild",
        "公会模板",
        "10.0.0",
        "MaaXXL-resources-guild.zip",
        &guild_ten,
    )
    .unwrap();
    let help_new = resources::bundle_pack("help", "9.9.9").unwrap();
    let help_new_pack = ResourcePack::new(
        "help",
        "帮助模板",
        "9.9.9",
        "MaaXXL-resources-help.zip",
        &help_new,
    )
    .unwrap();
    let mixed_manifest =
        resources_manifest(&[help_new_pack.clone(), guild_ten_pack.clone()]).unwrap();
    let mixed_check = Channel::Resources
        .check_with(Some(&mixed_manifest), &|pkg| match pkg.pack_id() {
            "guild" => "9.9.9".to_owned(),
            "help" => "9.9.8".to_owned(),
            _ => resources::BUILTIN_VERSION.to_owned(),
        })
        .unwrap();
    let mixed = maa_xxl::updates::stage_available(&dir, mixed_check, |pkg| {
        if pkg.pack_id() == "help" {
            Err("模拟帮助包下载失败".to_owned())
        } else {
            Ok(guild_ten.clone())
        }
    });
    assert_eq!(mixed.total, 2);
    assert_eq!(mixed.staged.len(), 1);
    assert_eq!(mixed.staged[0].pack_id(), "guild");
    let message = mixed.error.clone().unwrap_or_default();
    assert!(message.contains("帮助模板"), "{message}");
    assert!(message.contains("模拟帮助包下载失败"), "{message}");
    let loaded = Resources::load(&dir);
    assert_eq!(loaded.pack_count(), 2);
    assert_eq!(loaded.pack_version("guild"), "10.0.0");
    assert_eq!(loaded.pack_version("help"), "9.9.8");
    assert_eq!(loaded.version(), "10.0.0");

    let guild_eleven = resources::bundle_pack("guild", "11.0.0").unwrap();
    let guild_eleven_pack = ResourcePack::new(
        "guild",
        "公会模板",
        "11.0.0",
        "MaaXXL-resources-guild.zip",
        &guild_eleven,
    )
    .unwrap();
    let manifest_eleven = resources_manifest(&[guild_eleven_pack]).unwrap();
    let check_eleven = Channel::Resources
        .check("1.0.0", Some(&manifest_eleven))
        .unwrap();
    let failed =
        maa_xxl::updates::stage_available(&dir, check_eleven, |_| Ok(b"tampered".to_vec()));
    assert_eq!(failed.total, 1);
    assert!(failed.staged.is_empty());
    assert!(failed.error.is_some());
    let loaded = Resources::load(&dir);
    assert_eq!(loaded.pack_count(), 2);
    assert_eq!(loaded.pack_version("guild"), "10.0.0");
    assert_eq!(loaded.pack_version("help"), "9.9.8");
    std::fs::remove_dir_all(dir).unwrap();
}

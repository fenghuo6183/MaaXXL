use maa_xxl::updates::{Channel, Check};

#[test]
fn checks_each_channel_against_its_own_version_without_guessing() {
    let app = br#"{"kind":"program","version":"0.10.0","size":1000,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
    let res = br#"{"kind":"resources","version":"1.0.1","size":500,"sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}"#;
    assert!(matches!(
        Channel::Program.check("0.9.9", Some(app)),
        Ok(Check::Available(_))
    ));
    assert!(matches!(
        Channel::Resources.check("1.0.2", Some(res)),
        Ok(Check::Current)
    ));
    assert!(Channel::Resources.check("0.9.0", Some(app)).is_err());
    assert!(Channel::Program.check("0.9.0", Some(res)).is_err());
    assert!(matches!(
        Channel::Resources.check("1.0.0", None),
        Ok(Check::Unpublished)
    ));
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

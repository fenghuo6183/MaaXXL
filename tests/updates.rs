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

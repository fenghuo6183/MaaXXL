//! The replay interface is offline. A single frame must never establish a target.
use maa_xxl::pet::replay::{play, Plan};
use std::path::Path;

#[test]
fn no_implicit_character() {
    assert!(serde_json::from_str::<Plan>(r#"{"frames":["one.png"]}"#).is_err());
    let plan: Plan = serde_json::from_str(r#"{"role":0,"frames":["one.png"]}"#).unwrap();
    assert!(play(Path::new("."), &plan).unwrap_err().contains("角色"));
}

#[test]
fn require_an_ordered_pair_and_no_device_settings() {
    for frames in [
        vec![],
        vec!["single.png".into()],
        vec!["same.png".into(); 129],
    ] {
        let plan = Plan {
            role: 12345,
            rounds: true,
            frames,
        };
        assert!(play(Path::new("."), &plan).unwrap_err().contains("帧"));
    }
    assert!(serde_json::from_str::<Plan>(r#"{"role":12345,"frames":[],"device":"fake"}"#).is_err());
}

#[test]
fn an_empty_calibration_cannot_start_a_run() {
    let dir = std::env::temp_dir().join(format!("maa-pet-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("pet-library.json");
    std::fs::write(&path, br#"{"version":1,"roles":{},"cards":{},"pages":[]}"#).unwrap();
    let plan = Plan {
        role: 12345,
        rounds: true,
        frames: vec!["a.png".into(), "b.png".into()],
    };
    let result = play(&dir, &plan);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    assert!(result.unwrap_err().contains("识别库"));
}

use maa_xxl::inspect::{open_png, Profile};
use std::{fs, path::PathBuf};

struct Pack(PathBuf);

impl Pack {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("maa-xxl-{}-{tag}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let pack = Pack(dir);
        pack.config(
            r#"{"version":1,"source":"local","language":"zh-Hans","page":"daily",
          "canvas":[96,64],"anchors":[[0,0,24,16],[64,0,24,16]],
          "buttons":[[8,32,24,16],[56,32,24,16]]}"#,
        );
        for (name, tone) in [
            ("anchor1", 1),
            ("anchor2", 2),
            ("claimable", 3),
            ("claimed", 4),
            ("incomplete", 5),
            ("paid", 6),
        ] {
            pack.png(name, 24, 16, |x, y| pattern(tone, x, y));
        }
        pack
    }
    fn config(&self, json: &str) {
        fs::write(self.0.join("profile.json"), json).unwrap();
    }
    fn png(&self, name: &str, w: u32, h: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) {
        let f = fs::File::create(self.0.join(format!("{name}.png"))).unwrap();
        let mut enc = png::Encoder::new(f, w, h);
        enc.set_color(png::ColorType::Rgba);
        let mut rgb = vec![];
        for y in 0..h {
            for x in 0..w {
                rgb.extend(pixel(x, y));
            }
        }
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
    }
}
impl Drop for Pack {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn pattern(tone: u8, x: u32, y: u32) -> [u8; 4] {
    if (x / 4 + y / 4) % 2 == 0 {
        [tone * 40, 30, 220, 255]
    } else {
        [240, tone * 40, 15, 255]
    }
}
fn scene(x: u32, y: u32) -> [u8; 4] {
    for (left, top, tone) in [(0, 0, 1), (64, 0, 2), (8, 32, 3), (56, 32, 6)] {
        if (left..left + 24).contains(&x) && (top..top + 16).contains(&y) {
            return pattern(tone, x - left, y - top);
        }
    }
    [12, 13, 14, 255]
}

#[test]
fn offline_profile_matches_page_and_mixed_rows_at_double_resolution() {
    let pack = Pack::new("mixed");
    pack.png("input", 192, 128, |x, y| scene(x / 2, y / 2));
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
    let result = profile.inspect(&open_png(&pack.0.join("input.png")).unwrap());
    assert!(
        result.contains("日常任务")
            && result.contains("第 1 行 · 可领")
            && result.contains("第 2 行 · 付费"),
        "{result}"
    );
}

#[test]
fn wrong_page_overlay_wrong_shape_and_ambiguous_rows_never_claim() {
    let pack = Pack::new("unknown");
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
    for (w, h) in [(96, 64), (96, 96), (96, 32)] {
        pack.png("input", w, h, |x, y| {
            if h == 64 && x >= 64 && y < 16 {
                [255; 4]
            } else {
                scene(x, y)
            }
        });
        let result = profile.inspect(&open_png(&pack.0.join("input.png")).unwrap());
        assert!(
            result.contains("无法判断") && !result.contains("可领"),
            "{result}"
        );
    }
    pack.png("input", 96, 64, |x, y| {
        let mut c = scene(x, y);
        if (8..32).contains(&x) && (32..48).contains(&y) {
            c[if ((x - 8) / 4 + (y - 32) / 4) % 2 == 0 {
                0
            } else {
                1
            }] += 20;
        }
        c
    });
    let result = profile.inspect(&open_png(&pack.0.join("input.png")).unwrap());
    assert!(
        result.contains("第 1 行 · 无法判断") && result.contains("第 2 行 · 付费"),
        "{result}"
    );
}

#[test]
fn only_simplified_and_traditional_chinese_profiles_load() {
    let pack = Pack::new("language");
    let path = pack.0.join("profile.json");
    let json = fs::read_to_string(&path).unwrap();
    for code in ["en", "ja", "ko", "fr", "zh", "zh-CN", ""] {
        pack.config(&json.replace("zh-Hans", code));
        let Err(message) = Profile::load(&path) else {
            panic!("unexpectedly accepted {code:?}");
        };
        assert!(
            message.contains("简体中文") && message.contains("繁体中文"),
            "{message}"
        );
    }
    for (code, label) in [("zh-Hans", "简体中文"), ("zh-Hant", "繁体中文")] {
        pack.config(&json.replace("zh-Hans", code));
        let profile = Profile::load(&path).unwrap();
        assert_eq!(
            profile.description(),
            format!("本机模板 · {label} · 日常任务")
        );
    }
}

#[test]
fn invalid_geometry_missing_repeated_flat_or_transparent_templates_are_rejected() {
    let pack = Pack::new("invalid");
    let path = pack.0.join("profile.json");
    let json = fs::read_to_string(&path).unwrap();
    for (from, to) in [
        ("96,64", "0,64"),
        ("56,32", "80,32"),
        ("56,32", "9,32"),
        ("56,32", "4294967295,32"),
        ("daily", "other"),
        ("local", "???"),
    ] {
        pack.config(&json.replace(from, to));
        assert!(Profile::load(&path).is_err(), "{to}");
    }
    pack.config(&json);
    for tone in [0, 3, 7] {
        pack.png("paid", 24, 16, |x, y| match tone {
            0 => [125, 125, 125, 255],
            7 => [255, 20, 0, 0],
            _ => pattern(tone, x, y),
        });
        assert!(Profile::load(&path).is_err());
    }
    fs::remove_file(pack.0.join("paid.png")).unwrap();
    assert!(Profile::load(&path).is_err());
}

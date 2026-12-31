use maa_xxl::adb::Frame;
use maa_xxl::inspect::{open_png, Inspection, InspectionRow, Profile};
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
    fn scaled_scene(&self, w: u32, h: u32) -> Frame {
        self.png("input", w, h, |x, y| {
            scene((2 * x + 1) * 96 / (2 * w), (2 * y + 1) * 64 / (2 * h))
        });
        open_png(&self.0.join("input.png")).unwrap()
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

fn row(label: &'static str, rect: [u32; 4]) -> InspectionRow {
    InspectionRow { label, rect }
}

#[test]
fn offline_profile_matches_page_and_mixed_rows_at_double_resolution() {
    let pack = Pack::new("mixed");
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
    let image = pack.scaled_scene(192, 128);
    let Inspection { text, rows } = profile.inspect_rows(&image);
    assert_eq!(
        text,
        "页面 · 日常任务  /  双标记匹配\r\n第 1 行 · 可领\r\n第 2 行 · 付费"
    );
    assert_eq!(profile.inspect(&image), text);
    assert_eq!(
        rows,
        [
            row("可领", [16, 64, 48, 32]),
            row("付费", [112, 64, 48, 32]),
        ]
    );
}

#[test]
fn declared_states_allow_a_page_without_a_paid_button() {
    let pack = Pack::new("three-states");
    let path = pack.0.join("profile.json");
    let json = fs::read_to_string(&path).unwrap();
    fs::remove_file(pack.0.join("paid.png")).unwrap();
    pack.config(&json.replace(
        "\"buttons\":[[8,32,24,16],[56,32,24,16]]",
        "\"states\":[\"claimable\",\"claimed\",\"incomplete\"],\"buttons\":[[8,32,24,16],[56,32,24,16]]",
    ));
    let profile = Profile::load(&path).unwrap();
    let result = profile.inspect_rows(&pack.scaled_scene(96, 64));
    assert_eq!(
        result.text,
        "页面 · 日常任务  /  双标记匹配\r\n第 1 行 · 可领\r\n第 2 行 · 无法判断（不匹配）"
    );
}

#[test]
fn invalid_declared_states_are_rejected() {
    let pack = Pack::new("states-invalid");
    let path = pack.0.join("profile.json");
    let json = fs::read_to_string(&path).unwrap();
    for states in [
        "[]",
        "[\"claimable\",\"claimable\"]",
        "[\"unknown\"]",
        "[\"paid\",\"bogus\"]",
    ] {
        pack.config(&json.replace("\"buttons\":", &format!("\"states\":{states},\"buttons\":")));
        assert!(Profile::load(&path).is_err(), "{states}");
    }
}

#[test]
fn row_rectangles_cover_fractional_pixels_on_each_image_axis() {
    let pack = Pack::new("scaled");
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
    for (w, h, first, second) in [
        (48, 32, [4, 16, 12, 8], [28, 16, 12, 8]),
        (129, 86, [10, 43, 33, 22], [75, 43, 33, 22]),
        // At 250 x 167 the bottom edge is 125.25. Using the x scale would lose a pixel.
        (250, 167, [20, 83, 64, 43], [145, 83, 64, 43]),
        (288, 192, [24, 96, 72, 48], [168, 96, 72, 48]),
    ] {
        let result = profile.inspect_rows(&pack.scaled_scene(w, h));
        assert_eq!(
            result.rows,
            [row("可领", first), row("付费", second)],
            "{w}x{h}: {}",
            result.text
        );
    }
}

#[test]
fn unmatched_row_can_touch_the_bottom_right_image_edge() {
    let pack = Pack::new("edge");
    let path = pack.0.join("profile.json");
    let config = fs::read_to_string(&path).unwrap();
    pack.config(&config.replace("[56,32,24,16]", "[72,48,24,16]"));
    let profile = Profile::load(&path).unwrap();
    let result = profile.inspect_rows(&pack.scaled_scene(129, 86));
    assert_eq!(result.rows[1], row("无法判断（不匹配）", [96, 64, 33, 22]));
    assert!(result.text.ends_with("第 2 行 · 无法判断（不匹配）"));
}

#[test]
fn wrong_page_overlay_and_wrong_shape_report_the_reason_without_rows() {
    let pack = Pack::new("wrong-page");
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
    for (w, h, cover_x, reason) in [
        (96, 64, 0, "无法判断 · 页面标记 1 不符"),
        (96, 64, 64, "无法判断 · 页面标记 2 不符"),
        (96, 96, 96, "无法判断 · 画面比例或尺寸不符"),
        (96, 32, 96, "无法判断 · 画面比例或尺寸不符"),
        (45, 30, 45, "无法判断 · 画面比例或尺寸不符"),
        (291, 194, 291, "无法判断 · 画面比例或尺寸不符"),
    ] {
        pack.png("input", w, h, |x, y| {
            if (cover_x..cover_x + 24).contains(&x) && y < 16 {
                [255; 4]
            } else {
                scene(x, y)
            }
        });
        let image = open_png(&pack.0.join("input.png")).unwrap();
        let result = profile.inspect_rows(&image);
        assert_eq!(result.text, reason);
        assert_eq!(profile.inspect(&image), reason);
        assert!(result.rows.is_empty());
    }
}

#[test]
fn ambiguous_rows_stay_locatable_without_claiming() {
    let pack = Pack::new("unknown");
    let profile = Profile::load(&pack.0.join("profile.json")).unwrap();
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
    let result = profile.inspect_rows(&open_png(&pack.0.join("input.png")).unwrap());
    assert_eq!(
        result.text,
        "页面 · 日常任务  /  双标记匹配\r\n第 1 行 · 无法判断（相似）\r\n第 2 行 · 付费"
    );
    assert_eq!(
        result.rows,
        [
            row("无法判断（相似）", [8, 32, 24, 16]),
            row("付费", [56, 32, 24, 16]),
        ]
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

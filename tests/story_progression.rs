use maa_xxl::{
    adb::{Adb, Transport},
    story::push_story,
};
use std::{cell::RefCell, collections::VecDeque, fs, path::PathBuf, sync::atomic::AtomicBool};

#[derive(Default)]
struct Replay {
    frames: RefCell<VecDeque<Vec<u8>>>,
    actions: RefCell<Vec<String>>,
}

impl Transport for Replay {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        match args {
            ["devices", "-l"] => Ok(
                b"List of devices attached\n127.0.0.1:16384\tdevice model:Test transport_id:1\n"
                    .to_vec(),
            ),
            ["-s", _, "get-state"] => Ok(b"device".to_vec()),
            ["-s", _, "shell", "getprop", "ro.build.version.sdk"] => Ok(b"31".to_vec()),
            ["-s", _, "shell", "getprop", "ro.build.version.release"] => Ok(b"12".to_vec()),
            ["-s", _, "exec-out", "screencap", "-p"] => self
                .frames
                .borrow_mut()
                .pop_front()
                .ok_or("回放结束".into()),
            ["-s", _, "shell", "input", rest @ ..] => {
                self.actions.borrow_mut().push(rest.join(" "));
                Ok(vec![])
            }
            _ => panic!("unexpected command {args:?}"),
        }
    }
}

#[test]
fn cancellation_before_start_never_touches_the_game() {
    let adb = Adb(Replay::default());
    let device = adb.devices().unwrap().remove(0);
    let result = push_story(&adb, &device, &AtomicBool::new(true), |_| {});
    assert!(result.unwrap_err().contains("手动停止"));
    assert!(adb.0.actions.borrow().is_empty());
}

#[test]
#[ignore = "requires local PNGs and a manifest with independent expectations"]
fn local_story_replay() {
    let root = PathBuf::from(std::env::var_os("MAAXXL_STORY_REPLAY").unwrap());
    let cases: Vec<(Vec<String>, String, Vec<String>)> =
        serde_json::from_slice(&fs::read(root.join("cases.json")).unwrap()).unwrap();
    assert!(!cases.is_empty());
    let mut failures = 0;
    for (names, expected, commands) in cases {
        let adb = Adb(Replay::default());
        for name in &names {
            let data = fs::read(root.join(format!("{name}.png"))).unwrap();
            adb.0.frames.borrow_mut().extend([data.clone(), data]);
        }
        let device = adb.devices().unwrap().remove(0);
        let mut progress = Vec::new();
        let result = push_story(&adb, &device, &AtomicBool::new(false), |s| {
            progress.push(s.to_owned())
        });
        let actions = adb.0.actions.into_inner();
        eprintln!("{names:?} -> {result:?} {actions:?} {progress:?}");
        let message = result.unwrap_or_else(|e| e);
        let matches = actions.len() == commands.len()
            && actions.iter().zip(&commands).all(|(got, wanted)| {
                let coords = |s: &str| {
                    s.strip_prefix("tap ")
                        .and_then(|p| p.split_once(' '))
                        .and_then(|(x, y)| Some((x.parse::<u32>().ok()?, y.parse::<u32>().ok()?)))
                };
                match (coords(got), coords(wanted)) {
                    (Some((x, y)), Some((a, b))) => x.abs_diff(a) <= 3 && y.abs_diff(b) <= 3,
                    _ => got == wanted,
                }
            });
        failures += usize::from(!message.contains(&expected) || !matches);
    }
    assert_eq!(failures, 0);
}
// Public boundary tests use only the project's bundled samples. No private recording
// or account is required for the ordinary regression suite.
fn png_screen(parts: &[(&[u8], usize, usize)]) -> Vec<u8> {
    let mut out = vec![35u8; 1080 * 1920 * 3];
    for &(bytes, x, y) in parts {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut data = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut data).unwrap();
        let channels = info.color_type.samples();
        assert!(channels >= 3);
        for (i, pixel) in data[..info.buffer_size()]
            .chunks_exact(channels)
            .enumerate()
        {
            let at = ((y + i / info.width as usize) * 1080 + x + i % info.width as usize) * 3;
            out[at..at + 3].copy_from_slice(&pixel[..3]);
        }
    }
    let mut data = vec![];
    let mut encoder = png::Encoder::new(&mut data, 1080, 1920);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&out)
        .unwrap();
    data
}

fn replay(screens: Vec<Vec<u8>>) -> (Result<String, String>, Vec<String>) {
    let adb = Adb(Replay::default());
    *adb.0.frames.borrow_mut() = screens.into();
    let device = adb.devices().unwrap().remove(0);
    let result = push_story(&adb, &device, &AtomicBool::new(false), |_| {});
    (result, adb.0.actions.into_inner())
}

#[test]
fn a_frozen_lobby_is_not_tapped_twice() {
    let hall = png_screen(&[(
        include_bytes!("../assets/sortie/lobby_sortie.png"),
        472,
        1681,
    )]);
    let (result, taps) = replay(vec![hall; 4]);
    assert!(result.unwrap_err().contains("回放结束"));
    assert_eq!(taps, ["tap 557 1722"]);
}

#[test]
fn an_unstable_lobby_cannot_advance_past_a_refill_prompt() {
    let hall = png_screen(&[(
        include_bytes!("../assets/sortie/lobby_sortie.png"),
        472,
        1681,
    )]);
    let blocked = png_screen(&[
        (
            include_bytes!("../assets/sortie/lobby_sortie.png"),
            472,
            1681,
        ),
        (
            include_bytes!("../assets/sortie/energy_item_title.png"),
            430,
            430,
        ),
        (
            include_bytes!("../assets/sortie/energy_item_confirm.png"),
            570,
            1285,
        ),
    ]);
    let (result, taps) = replay(vec![hall, blocked.clone(), blocked]);
    assert!(result.unwrap().contains("未补充体力"));
    assert!(taps.is_empty());
}

#[test]
fn a_clear_screen_without_a_new_level_is_never_counted() {
    let victory = png_screen(&[
        (
            include_bytes!("../assets/story/result_clear.png"),
            345,
            1270,
        ),
        (include_bytes!("../assets/story/home_icon.png"), 955, 1775),
    ]);
    let (result, taps) = replay(vec![victory; 2]);
    assert!(result.unwrap_err().contains("回放结束"));
    assert!(taps.is_empty());
}

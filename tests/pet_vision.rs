//! Offline fixtures. The session markers are generated here, never shipped with the app.
use maa_xxl::{
    adb::Frame,
    inspect::open_png,
    pet::vision::{PetObservation, PetPage, PetVision, RoomAccess, RoomState},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Samples(PathBuf);

impl Samples {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("maa-pet-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let samples = Self(dir);
        samples.marker("home", 84, 61, 1);
        samples.marker("link", 65, 48, 2);
        samples.marker("film", 112, 20, 3);
        samples.marker("picker", 71, 22, 4);
        samples.marker("locked", 49, 59, 5);
        samples.marker("enter", 28, 47, 6);
        samples.marker("empty", 31, 32, 7);
        samples.marker("empty_dark", 31, 32, 8);
        samples
    }

    fn marker(&self, name: &str, width: u32, height: u32, seed: u32) {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let a = ((x / 5 * 37 + y / 4 * 23 + seed * 71) % 211) as u8;
                // The film strip has far lower contrast than the other markers.
                // Match its observed channel spread (~25) without shipping the crop.
                if name == "film" {
                    pixels.extend([a / 2, 110 - a / 2, a / 2]);
                } else {
                    pixels.extend([a, 220 - a, a / 2 + 50]);
                }
            }
        }
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        fs::write(self.0.join(format!("{name}.png")), bytes).unwrap();
    }

    fn vision(&self) -> PetVision {
        PetVision::load(&self.0).unwrap()
    }
    fn stamp(&self, f: &mut Frame, name: &str, x: u32, y: u32) {
        let image = open_png(&self.0.join(format!("{name}.png"))).unwrap();
        blit(f, &image, x, y);
    }
}

impl Drop for Samples {
    fn drop(&mut self) {
        for file in fs::read_dir(&self.0).unwrap().flatten() {
            fs::remove_file(file.path()).unwrap();
        }
        fs::remove_dir(&self.0).unwrap();
    }
}

fn asset(relative: &str) -> Frame {
    open_png(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(relative),
    )
    .unwrap()
}
fn blank() -> Frame {
    Frame {
        width: 720,
        height: 1280,
        bgra: [12, 17, 21, 255].repeat(720 * 1280),
    }
}
fn blit(f: &mut Frame, img: &Frame, x: u32, y: u32) {
    for (dy, row) in img.bgra.chunks_exact(4 * img.width as usize).enumerate() {
        let offset = ((y as usize + dy) * f.width as usize + x as usize) * 4;
        f.bgra[offset..offset + row.len()].copy_from_slice(row);
    }
}

#[test]
fn entry_needs_a_visible_lobby_and_rejects_a_dim_overlay() {
    let samples = Samples::new("lobby");
    let mut vision = samples.vision();
    let mut f = blank();
    samples.stamp(&mut f, "home", 80, 1162);
    assert_eq!(vision.inspect_frame(&f).unwrap(), PetObservation::default());
    blit(&mut f, &asset("work/lobby_work.png"), 628, 470);
    assert_eq!(vision.inspect_frame(&f).unwrap().page, PetPage::Lobby);
    for px in f.bgra.as_chunks_mut::<4>().0 {
        for ch in &mut px[..3] {
            *ch /= 3;
        }
    }
    assert_eq!(vision.inspect_frame(&f).unwrap(), PetObservation::default());
}

impl Samples {
    fn list(&self) -> Frame {
        let mut f = blank();
        self.stamp(&mut f, "link", 13, 57);
        self.stamp(&mut f, "film", 39, 201);
        self.stamp(&mut f, "film", 18, 518);
        self.stamp(&mut f, "film", 608, 856);
        blit(&mut f, &asset("guild/nav_back.png"), 19, 1194);
        f
    }
}

fn paint(f: &mut Frame, [x, y, w, h]: [u32; 4], rgb: [u8; 3]) {
    for dy in y..y + h {
        for dx in x..x + w {
            let i = ((dy * f.width + dx) * 4) as usize;
            f.bgra[i..i + 3].copy_from_slice(&[rgb[2], rgb[1], rgb[0]]);
        }
    }
}

#[test]
fn stable_list_needs_all_anchors_and_resets_on_a_gap() {
    let samples = Samples::new("gaps");
    let mut v = samples.vision();
    let f = samples.list();
    let unknown = PetObservation::default();
    assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
    assert_eq!(v.inspect_frame(&f).unwrap().page, PetPage::List);
    for region in [
        [13, 57, 65, 48],
        [39, 201, 112, 20],
        [19, 1194, 55, 34],
        [18, 518, 112, 20],
        [608, 856, 112, 20],
    ] {
        let mut missing = f.clone();
        paint(&mut missing, region, [0; 3]);
        assert_eq!(v.inspect_frame(&missing).unwrap(), unknown);
        assert_eq!(v.inspect_frame(&missing).unwrap(), unknown);
        assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
        assert_eq!(v.inspect_frame(&f).unwrap().page, PetPage::List);
    }
    let mut partial = f.clone();
    partial.bgra.pop();
    assert!(v.inspect_frame(&partial).is_err());
    assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
    let mut bad = blank();
    bad.width = u32::MAX;
    assert!(v.inspect_frame(&bad).is_err());
    bad.width = 1280;
    bad.height = 720;
    assert!(v.inspect_frame(&bad).is_err());
}

#[test]
fn sliding_rooms_picker_and_conflicting_pages_are_not_a_stable_list() {
    let samples = Samples::new("slide");
    let mut v = samples.vision();
    let mut f = samples.list();
    let unknown = PetObservation::default();
    assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
    paint(&mut f, [608, 856, 112, 20], [0; 3]);
    samples.stamp(&mut f, "film", 595, 856);
    assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
    assert_eq!(v.inspect_frame(&f).unwrap().page, PetPage::List);
    let mut picker = f.clone();
    samples.stamp(&mut picker, "picker", 322, 470);
    for _ in 0..2 {
        assert_eq!(v.inspect_frame(&picker).unwrap(), unknown);
    }
    samples.stamp(&mut f, "home", 80, 1162);
    blit(&mut f, &asset("work/lobby_work.png"), 628, 470);
    for _ in 0..2 {
        assert_eq!(v.inspect_frame(&f).unwrap(), unknown);
    }
}

use maa_xxl::pet::vision::SettlementState;

fn button(f: &mut Frame, x: u32, left: &str, right: &str, fill: [u8; 3]) {
    paint(f, [x + 3, 1188, 153, 46], fill);
    blit(f, &asset(&format!("guild/claim_{left}_left.png")), x, 1186);
    blit(
        f,
        &asset(&format!("guild/claim_{right}_right.png")),
        x + 130,
        1186,
    );
}
fn stable(v: &mut PetVision, f: &Frame) -> PetObservation {
    v.inspect_frame(f).unwrap();
    let reading = v.inspect_frame(f).unwrap();
    assert_eq!(reading.page, PetPage::List);
    reading
}
const GOLD: [u8; 3] = [247, 218, 64];
const GRAY: [u8; 3] = [129, 125, 124];

#[test]
fn settlement_requires_matching_edges_and_fill_on_the_right() {
    use SettlementState::*;
    let samples = Samples::new("settlement");
    let mut v = samples.vision();
    for (left, right, fill, expected) in [
        ("gold", "gold", GOLD, Available),
        ("gray", "gray", GRAY, Unavailable),
        ("gold", "gray", GOLD, Unknown),
        ("gray", "gold", GRAY, Unknown),
        ("gold", "gold", GRAY, Unknown),
        ("gray", "gray", GOLD, Unknown),
    ] {
        let mut f = samples.list();
        button(&mut f, 373, left, right, fill);
        assert_eq!(stable(&mut v, &f).settlement, expected);
    }
    let mut f = samples.list();
    button(&mut f, 187, "gold", "gold", GOLD);
    assert_eq!(stable(&mut v, &f).settlement, Unknown);
    button(&mut f, 373, "gold", "gold", GOLD);
    assert_eq!(v.inspect_frame(&f).unwrap(), PetObservation::default());
    assert_eq!(v.inspect_frame(&f).unwrap().settlement, Available);
    paint(&mut f, [503, 1186, 30, 50], [0; 3]);
    assert_eq!(stable(&mut v, &f).settlement, Unknown);
    button(&mut f, 373, "gray", "gray", GRAY);
    paint(&mut f, [420, 1188, 65, 46], [0; 3]);
    assert_eq!(stable(&mut v, &f).settlement, Unknown);
}

impl Samples {
    fn working(&self, f: &mut Frame, row: usize) {
        let y = [381, 701, 1022][row];
        paint(f, [550, y, 156, 48], [195, 25, 206]);
        self.stamp(f, "enter", 551, y - 4);
    }
    fn idle(&self, f: &mut Frame, row: usize) {
        let y = [298, 619, 940][row];
        self.stamp(f, "empty", 345, y + 31);
        paint(f, [304, y + 6, 10, 10], [246, 239, 227]);
        paint(f, [410, y + 6, 10, 10], [246, 239, 227]);
    }
}
#[test]
fn all_three_slots_keep_independent_evidence_and_reject_conflicts() {
    use RoomState::*;
    let samples = Samples::new("rooms");
    let mut v = samples.vision();
    let mut f = samples.list();
    samples.working(&mut f, 0);
    samples.idle(&mut f, 1);
    paint(&mut f, [608, 856, 112, 20], [0; 3]);
    samples.stamp(&mut f, "locked", 335, 953);
    assert_eq!(stable(&mut v, &f).rooms, [Cultivating, Idle, NotOpen]);
    samples.idle(&mut f, 0);
    samples.working(&mut f, 2);
    assert_eq!(stable(&mut v, &f).rooms, [Unknown, Idle, Unknown]);
    paint(&mut f, [410, 625, 10, 10], [0; 3]);
    assert_eq!(stable(&mut v, &f).rooms, [Unknown; 3]);
    let mut g = samples.list();
    samples.idle(&mut g, 0);
    samples.stamp(&mut g, "locked", 335, 634);
    samples.working(&mut g, 2);
    assert_eq!(stable(&mut v, &g).rooms, [Idle, NotOpen, Cultivating]);
    paint(&mut g, [607, 1022, 99, 48], [0; 3]);
    assert_eq!(stable(&mut v, &g).rooms, [Idle, NotOpen, Unknown]);
    let mut h = samples.list();
    samples.working(&mut h, 1);
    samples.idle(&mut h, 2);
    assert_eq!(stable(&mut v, &h).rooms, [Unknown, Cultivating, Idle]);
}

#[test]
fn third_room_access_requires_fresh_evidence_after_each_change() {
    use RoomAccess::{Locked, Open};
    use RoomState::{Cleaning, Cultivating, Idle, Maxed, NotOpen};

    let samples = Samples::new("third-access");
    samples.marker("cleaning", 60, 22, 10);
    samples.marker("bond_max", 89, 23, 11);
    let mut v = samples.vision();
    let mut base = samples.list();
    samples.idle(&mut base, 0);
    samples.working(&mut base, 1);

    let mut locked = base.clone();
    paint(&mut locked, [590, 833, 130, 43], [0; 3]);
    samples.stamp(&mut locked, "locked", 335, 960);
    let mut idle = base.clone();
    samples.idle(&mut idle, 2);
    let mut active = base.clone();
    samples.working(&mut active, 2);
    let mut cleaning = base.clone();
    samples.stamp(&mut cleaning, "cleaning", 219, 1080);
    let mut maxed = base.clone();
    samples.stamp(&mut maxed, "bond_max", 355, 1080);
    let mut conflict = locked.clone();
    samples.working(&mut conflict, 2);

    for large in [false, true] {
        for (sample, state, access) in [
            (&locked, NotOpen, Locked),
            (&idle, Idle, Open),
            (&active, Cultivating, Open),
            (&cleaning, Cleaning, Open),
            (&maxed, Maxed, Open),
            (&base, RoomState::Unknown, RoomAccess::Unknown),
            (&conflict, RoomState::Unknown, RoomAccess::Unknown),
            (&active, Cultivating, Open),
            (&locked, NotOpen, Locked),
        ] {
            let scaled;
            let f = if large {
                scaled = enlarge(sample);
                &scaled
            } else {
                sample
            };
            let first = v.inspect_frame(f).unwrap();
            assert_eq!(first, PetObservation::default());
            assert_eq!(first.rooms[2].access(), RoomAccess::Unknown);
            let next = v.inspect_frame(f).unwrap();
            assert_eq!(next.page, PetPage::List);
            assert_eq!(next.rooms, [Idle, Cultivating, state]);
            assert_eq!(next.rooms.map(RoomState::access), [Open, Open, access]);
        }
    }
}

#[test]
fn only_the_back_arrows_small_horizontal_animation_can_move_between_frames() {
    let samples = Samples::new("back-motion");
    let mut v = samples.vision();
    let mut frame = samples.list();
    samples.working(&mut frame, 2);
    for (x, y, page) in [
        (4, 1195, PetPage::Unknown),
        (8, 1195, PetPage::List),
        (2, 1195, PetPage::List),
        (8, 1195, PetPage::List),
        (3, 1195, PetPage::List),
        (8, 1195, PetPage::List),
        (13, 1195, PetPage::Unknown),
        (13, 1196, PetPage::Unknown),
        (13, 1196, PetPage::List),
        (8, 1196, PetPage::Unknown),
        (2, 1196, PetPage::Unknown),
    ] {
        paint(&mut frame, [0, 1174, 87, 76], [0; 3]);
        blit(&mut frame, &asset("guild/nav_back.png"), x, y);
        let result = v.inspect_frame(&frame).unwrap();
        assert_eq!(result.page, page, "back arrow at ({x}, {y})");
        if page == PetPage::List {
            assert_eq!(result.rooms[2], RoomState::Cultivating);
        } else {
            assert_eq!(result, PetObservation::default());
        }
    }
}

#[test]
fn noisy_lock_needs_the_dim_strip_at_the_far_edge() {
    let samples = Samples::new("dim-strip");
    let mut v = samples.vision();
    let mut f = samples.list();
    let mut lock = open_png(&samples.0.join("locked.png")).unwrap();
    for px in lock.bgra.as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c += 22;
        }
    }
    blit(&mut f, &lock, 335, 960);
    paint(&mut f, [590, 833, 130, 43], [0; 3]);
    let mut strip = open_png(&samples.0.join("film.png")).unwrap();
    for px in strip.bgra.as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c = (u16::from(*c) * 3 / 8) as u8;
        }
    }
    blit(&mut f, &strip, 39, 840);
    for _ in 0..2 {
        assert_eq!(v.inspect_frame(&f).unwrap(), PetObservation::default());
    }
    blit(&mut f, &strip, 599, 840);
    assert_eq!(stable(&mut v, &f).rooms[2], RoomState::NotOpen);
    paint(&mut f, [320, 946, 80, 85], [0; 3]);
    for _ in 0..2 {
        assert_eq!(v.inspect_frame(&f).unwrap(), PetObservation::default());
    }
}

#[test]
fn idle_plus_keeps_its_shape_on_different_backgrounds() {
    let samples = Samples::new("plus");
    let mut template = blank();
    // A generated cream cross over a different background in each room.
    let cross = |f: &mut Frame, x: u32, y: u32| {
        paint(f, [x + 12, y + 3, 7, 26], [247, 239, 227]);
        paint(f, [x + 2, y + 13, 27, 7], [247, 239, 227]);
    };
    cross(&mut template, 0, 0);
    let mut data = Vec::new();
    for row in template.bgra.as_chunks::<{ 720 * 4 }>().0.iter().take(32) {
        for px in row.as_chunks::<4>().0.iter().take(31) {
            data.extend([px[2], px[1], px[0]]);
        }
    }
    let mut enc = png::Encoder::new(
        fs::File::create(samples.0.join("empty.png")).unwrap(),
        31,
        32,
    );
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&data).unwrap();
    let mut v = samples.vision();
    let mut f = samples.list();
    for (dy, color) in [(0, [19, 40, 45]), (321, [83, 55, 33])] {
        paint(&mut f, [345, 331 + dy, 31, 32], color);
        cross(&mut f, 345, 331 + dy);
        for x in [304, 410] {
            paint(&mut f, [x, 302 + dy, 7, 3], [246, 239, 227]);
        }
    }
    assert_eq!(
        stable(&mut v, &f).rooms,
        [RoomState::Idle, RoomState::Idle, RoomState::Unknown]
    );
    paint(&mut f, [345, 331, 31, 32], [247, 239, 227]);
    paint(&mut f, [410, 623, 7, 3], [0; 3]);
    assert_eq!(stable(&mut v, &f).rooms, [RoomState::Unknown; 3]);
}

#[test]
fn compressed_gray_edges_still_need_alignment_and_both_ends() {
    let samples = Samples::new("gray-spacing");
    let mut v = samples.vision();
    for (gap, state) in [
        (127, SettlementState::Unavailable),
        (126, SettlementState::Unknown),
    ] {
        let mut f = samples.list();
        paint(&mut f, [376, 1188, 153, 46], GRAY);
        for (side, x) in [("left", 374), ("right", 374 + gap)] {
            let mut end = asset(&format!("guild/claim_gray_{side}.png"));
            for px in end.bgra.as_chunks_mut::<4>().0 {
                for c in &mut px[..3] {
                    *c = c.saturating_sub(16);
                }
            }
            blit(&mut f, &end, x, 1186);
        }
        assert_eq!(stable(&mut v, &f).settlement, state);
    }
}

#[test]
fn extra_status_labels_are_optional_local_evidence() {
    use RoomState::*;
    let samples = Samples::new("labels");
    let mut base = samples.vision();
    samples.marker("cleaning", 60, 22, 10);
    samples.marker("bond_max", 89, 23, 11);
    let mut v = samples.vision();
    let mut f = samples.list();
    samples.stamp(&mut f, "cleaning", 219, 438);
    samples.stamp(&mut f, "bond_max", 355, 759);
    assert_eq!(stable(&mut base, &f).rooms, [Unknown; 3]);
    assert_eq!(stable(&mut v, &f).rooms, [Cleaning, Maxed, Unknown]);
    samples.stamp(&mut f, "bond_max", 355, 438);
    samples.stamp(&mut f, "locked", 335, 634);
    assert_eq!(stable(&mut v, &f).rooms, [Unknown; 3]);
}

fn enlarge(f: &Frame) -> Frame {
    let mut out = Frame {
        width: 1080,
        height: 1920,
        bgra: vec![0; 1080 * 1920 * 4],
    };
    for y in 0..1920 {
        for x in 0..1080 {
            let src = (((2 * y + 1) / 3) * 720 + (2 * x + 1) / 3) * 4;
            let dest = (y * 1080 + x) * 4;
            out.bgra[dest..dest + 4].copy_from_slice(&f.bgra[src..src + 4]);
        }
    }
    out
}

#[test]
fn resolution_changes_restart_stability_and_preserve_button_and_room_semantics() {
    let samples = Samples::new("scale");
    let mut v = samples.vision();
    let mut f = samples.list();
    button(&mut f, 373, "gold", "gold", GOLD);
    samples.working(&mut f, 0);
    samples.idle(&mut f, 1);
    samples.stamp(&mut f, "locked", 335, 953);
    let reference = stable(&mut v, &f);
    let big = enlarge(&f);
    assert_eq!(v.inspect_frame(&big).unwrap(), PetObservation::default());
    assert_eq!(v.inspect_frame(&big).unwrap(), reference);
    assert_eq!(v.inspect_frame(&f).unwrap(), PetObservation::default());
    button(&mut f, 373, "gray", "gray", GRAY);
    assert_eq!(
        stable(&mut v, &enlarge(&f)).settlement,
        SettlementState::Unavailable
    );
}

#[test]
fn missing_invalid_and_uniform_templates_cannot_identify_a_page() {
    let samples = Samples::new("bad");
    let dir = &samples.0;
    samples.marker("cleaning", 3, 3, 1);
    assert!(PetVision::load(dir).is_err());
    fs::remove_file(dir.join("cleaning.png")).unwrap();
    let mut flat = Vec::new();
    png::Encoder::new(&mut flat, 65, 48)
        .write_header()
        .unwrap()
        .write_image_data(&[55; 65 * 48])
        .unwrap();
    fs::write(dir.join("link.png"), flat).unwrap();
    assert!(PetVision::load(dir).is_err());
    samples.marker("link", 64, 48, 2);
    assert!(PetVision::load(dir).is_err());
    fs::write(dir.join("link.png"), b"invalid").unwrap();
    assert!(PetVision::load(dir).is_err());
    fs::remove_file(dir.join("link.png")).unwrap();
    assert!(PetVision::load(dir).is_err());
}

#[test]
fn gold_on_cultivation_list_has_a_narrower_span_and_different_edges() {
    let samples = Samples::new("gold-spacing");
    let mut v = samples.vision();
    for (gap, expected) in [
        (127, SettlementState::Available),
        (126, SettlementState::Unknown),
    ] {
        let mut f = samples.list();
        paint(&mut f, [376, 1188, 153, 46], GOLD);
        for (side, x, delta) in [("left", 374, 20), ("right", 374 + gap, 22)] {
            let mut edge = asset(&format!("guild/claim_gold_{side}.png"));
            for px in edge.bgra.as_chunks_mut::<4>().0 {
                // Disturb only the outside of the corner. Darkening the whole
                // image also removes the button fill required by this test.
                if px[2] < 233 || px[1] < 205 {
                    for channel in &mut px[..3] {
                        *channel = channel.saturating_sub(delta);
                    }
                }
            }
            blit(&mut f, &edge, x, 1186);
        }
        assert_eq!(stable(&mut v, &f).settlement, expected);
    }
}

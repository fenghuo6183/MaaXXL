use maa_xxl::{characters::Library, inspect::open_png};
use std::path::Path;

#[test]
#[ignore = "requires locally indexed original cards and private emulator captures"]
fn captured_roster_is_distinct_from_the_catalog() {
    let root = Path::new("work/character");
    let library = Library::open(Path::new("dist/characters")).unwrap();
    assert_eq!(library.cards.len(), 243);
    for p in ["roster", "back2"] {
        let frame = open_png(&root.join(format!("{p}.png"))).unwrap();
        let found = library.identify(&frame).unwrap();
        let ids: Vec<_> = found.iter().map(|r| r.id).collect();
        assert_eq!(ids, [10301, 10302, 10202, 10206, 10207]);
        assert!(found.iter().all(|r| r.state == "未脱衣"));
    }
    for p in ["detail", "bond", "plus", "evolve", "looks"] {
        let frame = open_png(&root.join(format!("{p}.png"))).unwrap();
        assert!(library.identify(&frame).is_err(), "{p}");
    }
}

// Opt-in live navigation. The selected offline app must already be running and idle.
#[test]
#[ignore = "manual opt-in with explicit offline emulator serial and adb.exe"]
fn live_roster() {
    use maa_xxl::{
        adb::{Adb, Program},
        login::OFFLINE_PACKAGE,
        profiles::{AppTransport, GameApp, OFFPLUS_PACKAGE},
    };
    let adb = Adb(Program(std::env::var_os("CARD_TEST_ADB").unwrap().into()));
    let serial = std::env::var("CARD_TEST_SERIAL").unwrap();
    let dev = adb
        .devices()
        .unwrap()
        .into_iter()
        .find(|d| d.serial == serial && d.state == "device")
        .unwrap();
    let app = GameApp {
        user: 0,
        package: match std::env::var("CARD_TEST_APP").unwrap().as_str() {
            "offplus" => OFFPLUS_PACKAGE,
            "offline" => OFFLINE_PACKAGE,
            _ => panic!("offline only"),
        },
    };
    let guarded = Adb(AppTransport { adb: &adb, app });
    guarded.0.check_foreground(&serial).unwrap();
    let lib = Library::open(Path::new("dist/characters")).unwrap();
    let result = lib.scan(&guarded, &dev).unwrap();
    assert!(!result.is_empty());
    for buddy in result {
        println!("{} {} {}", buddy.id, buddy.name, buddy.state)
    }
}

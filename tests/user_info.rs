use maa_xxl::user_info::{classify_outfit, Ownership};

#[test]
fn selected_outfit_requires_its_own_action_and_highlight() {
    use Ownership::*;
    assert_eq!(classify_outfit("解锁", true), Pending);
    assert_eq!(classify_outfit("解锁", false), Unknown);
    assert_eq!(classify_outfit("培欲获得", false), Unavailable);
    assert_eq!(classify_outfit("着装中", false), Wearing);
    assert_eq!(classify_outfit("着装", true), Owned);
    assert_eq!(classify_outfit("", true), Unknown);
    assert_eq!(classify_outfit("未解锁", true), Unknown);
    assert_eq!(classify_outfit("预览·脱衣", false), Unknown);
    assert_eq!(classify_outfit("解锁着装中", true), Unknown);
}

#[cfg(windows)]
#[test]
#[ignore = "requires local screenshots from the offline client"]
fn real_selection() {
    use maa_xxl::{
        inspect::open_png,
        user_info::{read_selection, Entry},
    };
    use std::path::Path;
    let root = std::env::var("INFO_SAMPLES").unwrap();
    let read = |f: &str| read_selection(&open_png(&Path::new(&root).join(f)).unwrap());
    assert_eq!(
        read("preview_stable.png").unwrap(),
        Entry::Outfit {
            partner: "孟叔".into(),
            name: "孟叔·脱衣".into(),
            state: Ownership::Pending,
            action: "解锁".into()
        }
    );
    assert_eq!(
        read("preview_meng.png").unwrap(),
        Entry::Outfit {
            partner: "孟叔".into(),
            name: "孟叔·脱衣".into(),
            state: Ownership::Unavailable,
            action: "培欲获得".into()
        }
    );
    assert_eq!(
        read("item.png").unwrap(),
        Entry::Item {
            name: "金酒铃".into(),
            count: 10008
        }
    );
    for f in ["bag.png", "roster.png", "card.png"] {
        assert!(read(f).is_err());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "uses local offline client screenshots, never a connected device"]
fn walk_real_pages_without_touching_actions() {
    use maa_xxl::{
        adb::{Adb, Transport},
        user_info::{scan, Mode, Progress},
    };
    use std::{
        cell::RefCell,
        path::PathBuf,
        sync::{atomic::AtomicBool, mpsc, Arc},
    };
    struct Replay(RefCell<&'static str>);
    impl Transport for Replay {
        fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
            match args{
                ["devices","-l"]=>Ok(b"List of devices attached\n127.0.0.1:16384 device model:offline transport_id:1\n".to_vec()),
                ["-s",_,"exec-out","screencap","-p"]=>std::fs::read(PathBuf::from(std::env::var("INFO_SAMPLES").unwrap()).join(format!("{}.png",self.0.borrow()))).map_err(|e|e.to_string()),
                ["-s",_,"shell","input","tap",x,y]=>{
                    let mut screen=self.0.borrow_mut();
                    let pt=(x.parse::<u32>().unwrap(),y.parse::<u32>().unwrap());
                    *screen=match (*screen,pt){
                        ("lobby_final",(690..=885,1540..=1660))=>"roster",
                        ("roster",(55..=178,335..=600))=>"card",
                        ("card",(970..=1040,231..=315))=>"wardrobe",
                        ("wardrobe",(640..=795,1560..=1675))=>"preview_stable",
                        ("preview_stable",(285..=447,1610..=1740))=>"wardrobe",
                        ("preview_stable",(637..=796,1550..=1679))=>return Err("end of recorded previews".into()),
                        ("bag",(85..=174,270..=333))=>"item",
                        ("item",(105..=222,112..=185))=>"bag",
                        ("bag",(245..=351,270..=333))=>return Err("end of recorded items".into()),
                        _=>panic!("unexpected tap on {screen} at {pt:?}"),
                    };Ok(vec![])
                }
                _=>panic!("unexpected transport call")
            }
        }
    }
    let run = |first, mode, stop| {
        let adb = Adb(Replay(RefCell::new(first)));
        let d = adb.devices().unwrap().remove(0);
        let (tx, rx) = mpsc::channel();
        let outcome = scan(&adb, &d, mode, Arc::new(AtomicBool::new(stop)), tx);
        let results = rx
            .try_iter()
            .filter_map(|v| match v {
                Progress::Found(e) => Some(e.display()),
                _ => None,
            })
            .collect::<Vec<_>>();
        (outcome, results)
    };
    assert!(run("lobby_final", Mode::Outfits, true).1.is_empty());
    let daily = Mode::Daily {
        roles: true,
        bag: true,
    };
    // Daily batches must not interpret a manually opened list as a lobby.
    let (result, entries) = run("bag", daily, false);
    assert!(result.unwrap_err().contains("大厅"));
    assert!(entries.is_empty());
    for (image, mode) in [
        ("item", Mode::CurrentOutfit),
        ("preview_stable", Mode::CurrentItem),
    ] {
        let (result, entries) = run(image, mode, false);
        assert!(result.is_err() && entries.is_empty());
    }
    let (outcome, got) = run("lobby_final", Mode::Outfits, false);
    assert_eq!(outcome.unwrap_err(), "end of recorded previews", "{got:?}");
    assert_eq!(got.len(), 2);
    assert!(got[0].contains("初始造型") && got[0].contains("着装中"));
    assert!(got[1].contains("孟叔·脱衣") && got[1].contains("待解锁"));
    // The first grid quantity is deliberately different from the recorded
    // detail. No other tile may be opened after the mismatch.
    let (outcome, got) = run("bag", Mode::Items, false);
    assert!(outcome.unwrap_err().contains("不一致"));
    assert!(got.is_empty());
}

#[test]
fn an_outfit_update_is_scoped_to_one_partner() {
    use maa_xxl::user_info::Entry;
    let entry = |partner: &str, state| Entry::Outfit {
        partner: partner.into(),
        name: "初始造型".into(),
        state,
        action: String::new(),
    };
    let first = entry("甲", Ownership::Wearing);
    assert!(first.same_selection(&entry("甲", Ownership::Owned)));
    assert!(!first.same_selection(&entry("乙", Ownership::Wearing)));
    assert!(!first.same_selection(&Entry::Item {
        name: "初始造型".into(),
        count: 1
    }));
    assert!(entry("甲", Ownership::Pending)
        .display()
        .contains("已获得 · 待解锁"));
}

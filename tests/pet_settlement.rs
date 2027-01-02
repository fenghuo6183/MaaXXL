//! Optional end-to-end replay using the operator's own full-size PNGs.
//! No device transport, player data or screenshots are distributed with the tests.
use maa_xxl::{
    adb::{Adb, Transport},
    pet,
};
use std::{cell::RefCell, collections::VecDeque, fs, path::PathBuf};

#[derive(Default)]
struct Replay {
    frames: RefCell<VecDeque<Vec<u8>>>,
    taps: RefCell<Vec<(u32, u32)>>,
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
                .ok_or("回放已结束".into()),
            ["-s", _, "shell", "input", "tap", x, y] => {
                self.taps
                    .borrow_mut()
                    .push((x.parse().unwrap(), y.parse().unwrap()));
                Ok(Vec::new())
            }
            _ => panic!("unexpected device action: {args:?}"),
        }
    }
}

type Scenario = (Vec<String>, String, Vec<[u32; 4]>);

#[test]
#[ignore = "requires a private full-screen PNG replay directory"]
fn local_settlement_replay() {
    let dir = PathBuf::from(std::env::var_os("MAAXXL_PET_REPLAY").expect("set MAAXXL_PET_REPLAY"));
    let scenarios: Vec<Scenario> =
        serde_json::from_slice(&fs::read(dir.join("cases.json")).unwrap()).unwrap();
    assert!(!scenarios.is_empty());
    let mut failures = Vec::new();
    for (names, expected, regions) in scenarios {
        let adb = Adb(Replay::default());
        for n in &names {
            adb.0
                .frames
                .borrow_mut()
                .push_back(fs::read(dir.join(n)).unwrap());
        }
        let device = adb.devices().unwrap().remove(0);
        let outcome = pet::run(&adb, &device);
        let taps = adb.0.taps.borrow();
        eprintln!("{names:?} -> {outcome:?}, {taps:?}");
        let ok = match expected.as_str() {
            "claimed" => outcome == Ok(pet::Settlement::Claimed),
            "empty" => outcome == Ok(pet::Settlement::Empty),
            "stop" => outcome.is_err(),
            _ => panic!("unknown expectation"),
        };
        if !ok
            || taps.len() != regions.len()
            || !taps
                .iter()
                .zip(regions)
                .all(|(&(x, y), [l, t, r, b])| (l..=r).contains(&x) && (t..=b).contains(&y))
        {
            failures.push(names);
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

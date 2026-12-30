use crate::adb::*;
use std::{cell::RefCell, collections::VecDeque, process::Command, time::Duration};

const SERIAL: &str = "127.0.0.1:16384";
const DEVICES:&str="List of devices attached\r\nemulator-5554 device model:Pixel transport_id:4\r\n127.0.0.1:16384 device model:Pixel transport_id:5\r\n";
fn target() -> Device {
    Device {
        serial: SERIAL.into(),
        state: "device".into(),
        model: "Pixel".into(),
        transport: "5".into(),
    }
}
#[derive(Default)]
struct Script(RefCell<VecDeque<(String, Vec<u8>)>>);
impl Script {
    fn reply(&self, command: &str, output: impl AsRef<[u8]>) {
        self.0
            .borrow_mut()
            .push_back((command.to_owned(), output.as_ref().to_vec()));
    }
    fn diagnosis(&self, api: &str) {
        self.reply("devices -l", DEVICES);
        self.reply("-s 127.0.0.1:16384 get-state", "device");
        self.reply("-s 127.0.0.1:16384 shell getprop ro.build.version.sdk", api);
        self.reply(
            "-s 127.0.0.1:16384 shell getprop ro.build.version.release",
            "13",
        );
    }
}
impl Transport for Script {
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let (command, out) = self
            .0
            .borrow_mut()
            .pop_front()
            .expect("Unexpected extra ADB call");
        assert_eq!(args.join(" "), command);
        Ok(out)
    }
}
fn sample() -> Vec<u8> {
    let mut bytes = vec![];
    let mut enc = png::Encoder::new(&mut bytes, 2, 1);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header()
        .unwrap()
        .write_image_data(&[10, 20, 30, 255, 90, 80, 70, 255])
        .unwrap();
    bytes
}
#[test]
fn only_local_emulators_are_listed() {
    let script = Script::default();
    script.reply("devices -l",format!("{DEVICES}192.168.0.1:5555 device\nUSB123 device\n[::1]:23 unauthorized\nlocalhost:5556 offline\nlocalhost.fake:22 device\n127.0.0.1:0 device\nemulator-65536 device"));
    let list = Adb(script).devices().unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[1], target());
    assert_eq!(list[2].state, "unauthorized");
    assert_eq!(list[3].state, "offline");
}
#[test]
fn empty_device_list_differs_from_wrong_program() {
    let adb = Adb(Script::default());
    adb.0.reply("devices -l", "List of devices attached\n");
    adb.0.reply("devices -l", "unrelated");
    assert!(adb.devices().unwrap().is_empty());
    assert!(adb.devices().is_err());
}
#[test]
fn invalid_port_never_starts_a_process() {
    for port in [
        "0",
        "65536",
        "1:2",
        "+80",
        "",
        "999999",
        "127.0.0.1:10",
        "abc",
    ] {
        assert!(Adb(Script::default()).connect(port).is_err());
    }
}
#[test]
fn connecting_requires_exact_loopback_and_a_matching_device() {
    let adb = Adb(Script::default());
    for part in ["connected to", "already connected to"] {
        adb.0
            .reply("connect 127.0.0.1:16384", format!("{part} {SERIAL}"));
        adb.0.reply("devices -l", DEVICES);
        assert_eq!(adb.connect(" 16384 ").unwrap()[1], target());
    }
    adb.0
        .reply("connect 127.0.0.1:16384", format!("connected to {SERIAL}"));
    adb.0.reply("devices -l", "List of devices attached");
    assert!(adb.connect("16384").is_err());
}
#[test]
fn adb_connect_can_report_failure_with_success_exit() {
    let adb = Adb(Script::default());
    adb.0.reply("connect 127.0.0.1:16384", "failed to connect");
    assert!(adb.connect("16384").is_err());
}
#[test]
fn remote_serial_is_never_queried() {
    let d = Device {
        serial: "10.0.0.1:5555".into(),
        ..target()
    };
    assert!(Adb(Script::default()).diagnose(&d).is_err());
}
#[test]
fn disconnected_replaced_and_ambiguous_targets_are_rejected() {
    for list in [
        DEVICES.replace(SERIAL, "emulator-5556"),
        DEVICES.replace("id:5", "id:9"),
        format!("{DEVICES}{SERIAL} device"),
    ] {
        let adb = Adb(Script::default());
        adb.0.reply("devices -l", list);
        assert!(adb.diagnose(&target()).is_err());
    }
}
#[test]
fn unready_devices_stop_before_reading_properties() {
    for state in ["unauthorized", "offline"] {
        let adb = Adb(Script::default());
        adb.0.reply(
            "devices -l",
            DEVICES.replace("device model", &format!("{state} model")),
        );
        assert!(adb.diagnose(&target()).is_err());
    }
}
#[test]
fn state_can_change_after_listing() {
    let adb = Adb(Script::default());
    adb.0.reply("devices -l", DEVICES);
    adb.0.reply("-s 127.0.0.1:16384 get-state", "offline");
    assert!(adb.diagnose(&target()).is_err());
}
#[test]
fn system_version_must_be_valid() {
    let adb = Adb(Script::default());
    adb.0.diagnosis("unknown");
    assert!(adb.diagnose(&target()).is_err());
}
#[test]
fn old_android_allows_diagnosis_but_blocks_capture() {
    let adb = Adb(Script::default());
    adb.0.diagnosis("28");
    assert_eq!(adb.diagnose(&target()).unwrap().api, 28);
    adb.0.diagnosis("28");
    assert!(adb.capture(&target()).is_err());
}
#[test]
fn captures_only_the_explicit_second_device_and_decodes_color() {
    let adb = Adb(Script::default());
    adb.0.diagnosis("29");
    adb.0
        .reply("-s 127.0.0.1:16384 exec-out screencap -p", sample());
    adb.0.reply("devices -l", DEVICES);
    let frame = adb.capture(&target()).unwrap();
    assert_eq!((frame.width, frame.height), (2, 1));
    assert_eq!(frame.bgra, [30, 20, 10, 255, 70, 80, 90, 255]);
    assert!(adb.0 .0.borrow().is_empty());
}
#[test]
fn reconnect_during_capture_discards_image() {
    let adb = Adb(Script::default());
    adb.0.diagnosis("33");
    adb.0
        .reply("-s 127.0.0.1:16384 exec-out screencap -p", sample());
    adb.0.reply("devices -l", DEVICES.replace("id:5", "id:9"));
    assert!(adb.capture(&target()).is_err());
}
#[test]
fn damaged_and_truncated_png_are_rejected() {
    let mut corrupt = sample();
    let pos = corrupt.windows(4).position(|w| w == b"IDAT").unwrap();
    corrupt[pos + 5] ^= 1;
    for data in [b"bad".to_vec(), sample()[..44].to_vec(), corrupt] {
        assert!(decode(&data).is_err());
    }
}
#[test]
fn stalled_child_is_stopped() {
    if std::env::var_os("MAA_TEST_CHILD").is_some() {
        std::thread::sleep(Duration::from_secs(12));
        return;
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "tests::stalled_child_is_stopped"])
        .env("MAA_TEST_CHILD", "1");
    let start = std::time::Instant::now();
    assert!(execute(command, Duration::from_millis(200))
        .unwrap_err()
        .contains("超时"));
    assert!(start.elapsed() < Duration::from_secs(5));
}

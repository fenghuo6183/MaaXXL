//! Opt-in verification for one specific running MuMu instance, without displaying or saving pixels.
use maa_xxl::{
    adb::{Adb, Program},
    ports,
};

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let adb = Adb(Program(
        args.next().ok_or("请指定已核实的 MuMu adb.exe。")?.into(),
    ));
    let index = args
        .next()
        .and_then(|s| s.to_str()?.parse::<u32>().ok())
        .ok_or("请指定实例编号。")?;
    if !ports::is_mumu(&adb.0 .0) || args.next().is_some() {
        return Err("仅支持本机已注册的 MuMu 安装。".into());
    }
    let list = ports::refresh(&adb)?;
    let expected = format!("MuMu #{index}");
    let [device] = list.devices.as_slice() else {
        return Err("只在单实例环境核验。".into());
    };
    let mut running = list.instances.iter().filter(|i| i.running);
    if !running
        .next()
        .is_some_and(|i| i.index == u64::from(index) && i.device_index(&list.devices) == Some(0))
        || running.next().is_some()
    {
        return Err("所选实例与管理器不一致。".into());
    }
    let version = adb.diagnose(device)?;
    let image = adb.capture(device)?;
    let pixels = image.bgra.as_chunks::<4>().0;
    if !pixels.iter().any(|px| px != &pixels[0]) {
        return Err("截图为单色，请检查实例画面。".into());
    }
    println!(
        "PASS {expected} · API {} · {}×{} · 设备复核通过，非单色",
        version.api, image.width, image.height
    );
    Ok(())
}

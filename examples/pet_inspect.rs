//! Offline replay only. Do not print account data, screen contents or local paths.
use maa_xxl::{
    inspect::open_png,
    pet::vision::{PetVision, RoomState},
};
use std::{env, path::Path, process::ExitCode};

fn replay() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let usage = "用法：pet_inspect [--rooms] <本地 session 模板目录> <第一帧.png> [第二帧.png …]";
    let first = args.next().ok_or(usage)?;
    let show_rooms = first == "--rooms";
    let dir = if show_rooms {
        args.next().ok_or(usage)?
    } else {
        first
    };
    if args.len() == 0 {
        return Err(usage.into());
    }
    let mut vision = PetVision::load(Path::new(&dir))?;
    for (i, path) in args.enumerate() {
        let index = i + 1;
        let frame = open_png(Path::new(&path)).map_err(|e| format!("第 {index} 帧：{e}"))?;
        let result = vision
            .inspect_frame(&frame)
            .map_err(|e| format!("第 {index} 帧：{e}"))?;
        let access = if show_rooms {
            format!("\t{:?}", result.rooms.map(RoomState::access))
        } else {
            String::new()
        };
        println!(
            "{index}\t{:?}\t{:?}\t{:?}{access}",
            result.page, result.settlement, result.rooms
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match replay() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

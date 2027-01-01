//! One immutable template snapshot per process. The recognition modules cache
//! decoded images, so installing a pack must never change a running task.
use crate::updates::{atomic_write, stable_version};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::Path,
    sync::OnceLock,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// Built-in templates are the fallback; an installed pack must be newer to activate.
pub const BUILTIN_VERSION: &str = "1.0.0";
/// Version of the resource pack included in deliveries and published on GitHub Releases.
pub const RELEASE_VERSION: &str = "1.0.1";
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const ACTIVE_FILE: &str = "resources.zip";
const BAD_PACK: &str = "资源包不完整或格式错误，请重新获取。";
const INCOMPATIBLE: &str = "资源包与当前程序不兼容，请先检查程序更新。";

// Explicit allowlist: never ship extra screenshots or test fixtures from assets/.
macro_rules! templates {
    ($($name:literal,)*) => {
        const BUILTIN: &[(&str, &[u8])] = &[$(($name, include_bytes!(concat!("../assets/", $name))),)*];
    }
}
templates! {
    "guild/claim_gold_left.png",
    "guild/claim_gold_right.png",
    "guild/claim_gray_left.png",
    "guild/claim_gray_right.png",
    "guild/gear.png",
    "guild/home_flag.png",
    "guild/lobby_work.png",
    "guild/nav_back.png",
    "guild/nav_home.png",
    "guild/reset.png",
    "guild/sign_button.png",
    "guild/sign_coin.png",
    "guild/sign_people.png",
    "guild/sign_target.png",
    "guild/target.png",
    "guild/title.png",
    "help/left_arrow.png",
    "help/right_arrow.png",
    "login/account_unbound.png",
    "login/checkin_card08.png",
    "login/checkin_claimable.png",
    "login/checkin_claimed.png",
    "login/checkin_complete.png",
    "login/checkin_reward.png",
    "login/event_welcome.png",
    "login/event_winter.png",
    "login/event_year_end.png",
    "login/health_warning.png",
    "login/lobby_market.png",
    "login/notify_permission.png",
    "login/recommend_text.png",
    "login/title_badge.png",
    "login/title_clean.png",
    "login/title_tap.png",
    "market/badge_20off.png",
    "market/badge_50off.png",
    "market/badge_free.png",
    "market/bell_gold.png",
    "market/bell_silver.png",
    "market/buy_left.png",
    "market/buy_right.png",
    "market/currency_coin.png",
    "market/currency_diamond.png",
    "market/currency_work.png",
    "market/market_bag.png",
    "market/market_daily_tab.png",
    "market/nav_back.png",
    "market/nav_cancel.png",
    "market/nav_panel.png",
    "market/nav_quantity.png",
    "market/price_free.png",
    "market/quantity_active.png",
    "quest/lobby_quest.png",
    "quest/quest_back.png",
    "quest/quest_chest_plain.png",
    "quest/quest_header.png",
    "quest/quest_onekey.png",
    "sausage/back_closed.png",
    "sausage/back_result.png",
    "sausage/banner.png",
    "sausage/bolt.png",
    "sausage/entry.png",
    "sausage/home.png",
    "sausage/lobby_party.png",
    "sausage/title.png",
    "sortie/energy_gem_confirm.png",
    "sortie/energy_gem_title.png",
    "sortie/energy_item_confirm.png",
    "sortie/energy_item_title.png",
    "sortie/event_level_header.png",
    "sortie/event_level_row.png",
    "sortie/event_level_row_magic7.png",
    "sortie/event_list.png",
    "sortie/event_lobby.png",
    "sortie/lobby_sortie.png",
    "sortie/prepare_sweep.png",
    "sortie/sortie_menu.png",
    "sortie/sweep_dialog_confirm.png",
    "sortie/sweep_dialog_title.png",
    "sortie/sweep_result_done.png",
    "story/battle_auto_off.png",
    "story/battle_wave.png",
    "story/challenge_entry.png",
    "story/chapter_star.png",
    "story/home_icon.png",
    "story/material_jelly_level1.png",
    "story/material_jelly_row.png",
    "story/material_prepare_banner.png",
    "story/material_start.png",
    "story/material_workshop.png",
    "story/normal_switch.png",
    "story/result_clear.png",
    "story/result_fail.png",
    "story/story_chapter_icon.png",
    "story/story_entry.png",
    "story/story_hard_balance.png",
    "story/story_hard_row.png",
    "story/story_hard_switch.png",
    "story/story_hard_token.png",
    "story/story_hard_token_after.png",
    "story/story_hard_unit.png",
    "story/story_header.png",
    "story/story_normal_row.png",
    "story/story_target_row.png",
    "story/target/event_ten.png",
    "story/target/event_ten_red.png",
    "story/target/raw/chapter_0.png",
    "story/target/raw/chapter_1.png",
    "story/target/raw/chapter_2.png",
    "story/target/raw/chapter_3.png",
    "story/target/raw/chapter_4.png",
    "story/target/raw/chapter_5.png",
    "story/target/raw/chapter_6.png",
    "story/target/raw/chapter_7.png",
    "story/target/raw/chapter_8.png",
    "story/target/raw/chapter_9.png",
    "story/target/raw/stage_0.png",
    "story/target/raw/stage_1.png",
    "story/target/raw/stage_2.png",
    "story/target/raw/stage_3.png",
    "story/target/raw/stage_4.png",
    "story/target/raw/stage_5.png",
    "story/target/raw/stage_6.png",
    "story/target/raw/stage_6_shift.png",
    "story/target/raw/stage_7.png",
    "story/target/raw/stage_8.png",
    "story/target/raw/stage_9.png",
    "summon/drink.png",
    "summon/gacha_close_edge.png",
    "summon/gacha_door.png",
    "summon/gacha_info.png",
    "summon/gacha_pool.png",
    "summon/gacha_single.png",
    "summon/gacha_ten.png",
    "summon/gacha_ten_light.png",
    "summon/gacha_ticket.png",
    "summon/gacha_title.png",
    "summon/gacha_wood.png",
    "summon/gache_free.png",
    "summon/nav_back.png",
    "work/btn_claim_left.png",
    "work/btn_claim_right.png",
    "work/btn_work_left.png",
    "work/btn_work_right.png",
    "work/confirm_cancel.png",
    "work/confirm_header.png",
    "work/confirm_submit_left.png",
    "work/confirm_submit_right.png",
    "work/confirm_tick.png",
    "work/lobby_work.png",
    "work/nav_back.png",
    "work/title.png",
}

fn builtin(name: &str) -> Result<&'static [u8], String> {
    BUILTIN
        .binary_search_by_key(&name, |&(path, _)| path)
        .map(|i| BUILTIN[i].1)
        .map_err(|_| INCOMPATIBLE.into())
}

#[derive(Default)]
pub struct Resources {
    version: Option<String>,
    images: BTreeMap<String, Vec<u8>>,
    warning: Option<String>,
}

static ACTIVE: OnceLock<Resources> = OnceLock::new();

pub fn activate(dir: Option<&Path>) -> &'static Resources {
    ACTIVE.get_or_init(|| dir.map(Resources::load).unwrap_or_default())
}

pub(crate) fn template(name: &str) -> Result<&'static [u8], String> {
    match ACTIVE.get() {
        Some(pack) => pack.image(name),
        None => builtin(name),
    }
}

impl Resources {
    pub fn version(&self) -> &str {
        self.version.as_deref().unwrap_or(BUILTIN_VERSION)
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn image(&self, name: &str) -> Result<&[u8], String> {
        if self.version.is_none() {
            return builtin(name);
        }
        self.images
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| INCOMPATIBLE.into())
    }

    pub fn load(dir: &Path) -> Self {
        let load = || -> Result<Self, String> {
            let file = match fs::File::open(dir.join(ACTIVE_FILE)) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
                Err(_) => return Err("无法读取已安装的资源包。".into()),
            };
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| BAD_PACK)?;
            let pack = Self::parse(&bytes)?;
            if stable_version(pack.version())? <= stable_version(BUILTIN_VERSION)? {
                return Ok(Self::default());
            }
            Ok(pack)
        };
        load().unwrap_or_else(|e| Self {
            warning: Some(e),
            ..Self::default()
        })
    }

    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(BAD_PACK.into());
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD_PACK)?;
        if zip.len() != BUILTIN.len() + 1 {
            return Err(INCOMPATIBLE.into());
        }
        let mut pack = Self::default();
        let mut remaining = MAX_BYTES;
        for i in 0..zip.len() {
            let file = zip.by_index(i).map_err(|_| BAD_PACK)?;
            if !file.is_file()
                || file.is_symlink()
                || file.encrypted()
                || file.compression() != CompressionMethod::Stored
                || file.size() > remaining
            {
                return Err(BAD_PACK.into());
            }
            let name = std::str::from_utf8(file.name_raw())
                .map_err(|_| BAD_PACK)?
                .to_owned();
            let size = file.size();
            remaining -= size;
            let mut data = Vec::new();
            file.take(size + 1)
                .read_to_end(&mut data)
                .map_err(|_| BAD_PACK)?;
            if data.len() as u64 != size {
                return Err(BAD_PACK.into());
            }
            if name == "VERSION" {
                let version = std::str::from_utf8(&data).map_err(|_| BAD_PACK)?;
                stable_version(version)?;
                pack.version = Some(version.to_owned());
            } else {
                validate_image(&name, &data)?;
                if pack.images.insert(name, data).is_some() {
                    return Err(BAD_PACK.into());
                }
            }
        }
        if pack.version.is_none() || pack.images.len() != BUILTIN.len() {
            return Err(BAD_PACK.into());
        }
        Ok(pack)
    }
}

fn validate_image(name: &str, bytes: &[u8]) -> Result<(), String> {
    let original = builtin(name)?;
    if bytes == original {
        return Ok(());
    }
    // Require the original crop geometry before allocating a decoded frame.
    if bytes.get(..24) != original.get(..24) {
        return Err(INCOMPATIBLE.into());
    }
    // Some guild and work images are shared with consumers that require opaque frames.
    if !matches!(name, "market/bell_gold.png" | "market/bell_silver.png") {
        crate::adb::decode(bytes).map_err(|_| BAD_PACK)?;
    } else {
        let mut reader = png::Decoder::new(bytes).read_info().map_err(|_| BAD_PACK)?;
        if reader.info().animation_control.is_some() {
            return Err(BAD_PACK.into());
        }
        reader
            .next_frame(&mut vec![0; reader.output_buffer_size()])
            .map_err(|_| BAD_PACK)?;
        reader.finish().map_err(|_| BAD_PACK)?;
    }
    Ok(())
}

/// Only files from the compiled template catalog are packaged. No filesystem extraction.
pub fn bundle(version: &str) -> Result<Vec<u8>, String> {
    stable_version(version)?;
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, data) in
        std::iter::once(("VERSION", version.as_bytes())).chain(BUILTIN.iter().copied())
    {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

pub fn install(dir: &Path, bytes: &[u8], expected: &str) -> Result<(), String> {
    let pack = Resources::parse(bytes)?;
    if pack.version() != expected {
        return Err("资源版本与清单不一致。".into());
    }
    let _lock = crate::updates::lock(dir)?;
    if stable_version(expected)? <= stable_version(Resources::load(dir).version())? {
        return Err("已有相同或更高版本的资源。".into());
    }
    atomic_write(&dir.join(ACTIVE_FILE), bytes)
}

pub fn restore(dir: &Path) -> Result<(), String> {
    let _lock = crate::updates::lock(dir)?;
    fs::rename(dir.join(ACTIVE_FILE), dir.join("resources.previous.zip"))
        .map_err(|_| "无法恢复内置资源，请检查目录权限。".into())
}

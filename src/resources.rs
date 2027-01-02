//! One immutable template snapshot per process. The recognition modules cache
//! decoded images, so installing a pack must never change a running task.
use crate::updates::{
    atomic_write, stable_version, valid_pack_id, validate_resource_packs, ResourcePack,
    DEFAULT_RESOURCE_ID,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// Built-in templates are the fallback; an installed pack must be newer to activate.
pub const BUILTIN_VERSION: &str = "1.0.0";
/// Version of the resource packs included in deliveries and published on GitHub Releases.
pub const RELEASE_VERSION: &str = "1.0.1";
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const ACTIVE_FILE: &str = "resources.zip";
pub const REGISTRY_FILE: &str = "packs.json";
pub const REGISTRY_PREVIOUS_FILE: &str = "packs.previous.json";
pub const PACKS_DIR: &str = "packs";
const REGISTRY_LIMIT: u64 = 128 * 1024;
const BAD_PACK: &str = "资源包不完整或格式错误，请重新获取。";
const INCOMPATIBLE: &str = "资源包与当前程序不兼容，请先检查程序更新。";

/// Category packs published in the resources-stable release. Every built-in
/// template belongs to exactly one top-level directory listed here.
pub const PACK_IDS: &[(&str, &str)] = &[
    ("guild", "公会模板"),
    ("help", "帮助模板"),
    ("login", "登录模板"),
    ("market", "市集模板"),
    ("quest", "任务模板"),
    ("sausage", "香肠伯模板"),
    ("sortie", "出击模板"),
    ("story", "剧情模板"),
    ("summon", "召唤模板"),
    ("work", "打工模板"),
];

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

#[derive(Debug, Clone)]
pub struct ActivePack {
    id: String,
    name: String,
    version: String,
}

impl ActivePack {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn version(&self) -> &str {
        &self.version
    }
}

#[derive(Default)]
pub struct Resources {
    /// Highest active version across the legacy bundle and all registry packs.
    version: Option<String>,
    legacy_version: Option<String>,
    packs: Vec<ActivePack>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    packs: Vec<ResourcePack>,
}

struct ParsedBundle {
    version: String,
    #[allow(dead_code)]
    id: Option<String>,
    images: BTreeMap<String, Vec<u8>>,
}

impl Resources {
    pub fn version(&self) -> &str {
        self.version.as_deref().unwrap_or(BUILTIN_VERSION)
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn packs(&self) -> &[ActivePack] {
        &self.packs
    }

    pub fn pack_count(&self) -> usize {
        self.packs.len() + usize::from(self.legacy_version.is_some())
    }

    /// Installed version for one pack id, falling back to the built-in version.
    pub fn pack_version(&self, id: &str) -> &str {
        if let Some(pack) = self.packs.iter().find(|pack| pack.id == id) {
            return &pack.version;
        }
        if id == DEFAULT_RESOURCE_ID {
            if let Some(version) = &self.legacy_version {
                return version;
            }
        }
        BUILTIN_VERSION
    }

    fn external(&self) -> bool {
        self.legacy_version.is_some() || !self.packs.is_empty()
    }

    pub fn image(&self, name: &str) -> Result<&[u8], String> {
        if !self.external() {
            return builtin(name);
        }
        match self.images.get(name) {
            Some(data) => Ok(data.as_slice()),
            None => builtin(name),
        }
    }

    pub fn load(dir: &Path) -> Self {
        Self::load_result(dir).unwrap_or_else(|e| Self {
            warning: Some(e),
            ..Self::default()
        })
    }

    fn load_result(dir: &Path) -> Result<Self, String> {
        let mut result = Self::default();
        if let Some(bytes) = read_optional_file(
            &dir.join(ACTIVE_FILE),
            MAX_BYTES,
            "无法读取已安装的资源包。",
            BAD_PACK,
        )? {
            let parsed = parse_bundle(&bytes, None)?;
            if stable_version(&parsed.version)? > stable_version(BUILTIN_VERSION)? {
                result.legacy_version = Some(parsed.version.clone());
                result.apply(&parsed);
            }
        }
        if let Some(bytes) = read_optional_file(
            &dir.join(REGISTRY_FILE),
            REGISTRY_LIMIT,
            "无法读取已安装的资源清单。",
            BAD_PACK,
        )? {
            let registry: Registry = serde_json::from_slice(&bytes).map_err(|_| BAD_PACK)?;
            validate_resource_packs(&registry.packs)?;
            for entry in &registry.packs {
                if stable_version(entry.version())? <= stable_version(BUILTIN_VERSION)? {
                    return Err(BAD_PACK.into());
                }
                let bytes =
                    read_optional_file(&pack_path(dir, entry), MAX_BYTES, BAD_PACK, BAD_PACK)?
                        .ok_or(BAD_PACK)?;
                if bytes.len() as u64 != entry.size()
                    || !entry
                        .sha256()
                        .eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(&bytes)))
                {
                    return Err(BAD_PACK.into());
                }
                let parsed = parse_bundle(&bytes, Some(entry.id()))?;
                if parsed.version != entry.version() {
                    return Err(BAD_PACK.into());
                }
                result.packs.push(ActivePack {
                    id: entry.id().to_owned(),
                    name: entry.name().to_owned(),
                    version: entry.version().to_owned(),
                });
                result.apply(&parsed);
            }
        }
        let mut versions = Vec::new();
        if let Some(version) = &result.legacy_version {
            versions.push(version.clone());
        }
        versions.extend(result.packs.iter().map(|pack| pack.version.clone()));
        let mut best: Option<semver::Version> = None;
        for version in versions {
            let parsed = stable_version(&version)?;
            if best.as_ref().map_or(true, |current| parsed > *current) {
                best = Some(parsed);
                result.version = Some(version);
            }
        }
        Ok(result)
    }

    fn apply(&mut self, parsed: &ParsedBundle) {
        for (name, data) in &parsed.images {
            self.images.insert(name.clone(), data.clone());
        }
    }
}

fn read_optional_file(
    path: &Path,
    limit: u64,
    read_error: &str,
    too_big: &str,
) -> Result<Option<Vec<u8>>, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(read_error.into()),
    };
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| read_error)?;
    if bytes.len() as u64 > limit {
        return Err(too_big.into());
    }
    Ok(Some(bytes))
}

/// Parse either the legacy full bundle (`expected_id` is None) or one category
/// pack (`expected_id` is Some). Only compiled template names are accepted.
fn parse_bundle(bytes: &[u8], expected_id: Option<&str>) -> Result<ParsedBundle, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(BAD_PACK.into());
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD_PACK)?;
    if zip.len() == 0 || zip.len() > BUILTIN.len() + 2 {
        return Err(BAD_PACK.into());
    }
    let mut version: Option<String> = None;
    let mut id: Option<String> = None;
    let mut images = BTreeMap::new();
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
        match name.as_str() {
            "VERSION" => {
                if version.is_some() {
                    return Err(BAD_PACK.into());
                }
                let value = std::str::from_utf8(&data).map_err(|_| BAD_PACK)?;
                stable_version(value)?;
                version = Some(value.to_owned());
            }
            "ID" => {
                if id.is_some() {
                    return Err(BAD_PACK.into());
                }
                let value = std::str::from_utf8(&data).map_err(|_| BAD_PACK)?;
                if !valid_pack_id(value) {
                    return Err(BAD_PACK.into());
                }
                id = Some(value.to_owned());
            }
            _ => {
                validate_image(&name, &data)?;
                if images.insert(name, data).is_some() {
                    return Err(BAD_PACK.into());
                }
            }
        }
    }
    let version = version.ok_or(BAD_PACK)?;
    match expected_id {
        Some(expected) => {
            if id.as_deref() != Some(expected) || images.is_empty() || images.len() > BUILTIN.len()
            {
                return Err(BAD_PACK.into());
            }
        }
        None => {
            if id.is_some() || images.len() != BUILTIN.len() {
                return Err(INCOMPATIBLE.into());
            }
        }
    }
    Ok(ParsedBundle {
        version,
        id,
        images,
    })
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
/// This legacy full bundle is still accepted by older clients and the current client.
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

/// Build one category pack with its own ID and VERSION metadata.
pub fn bundle_pack(id: &str, version: &str) -> Result<Vec<u8>, String> {
    stable_version(version)?;
    if !PACK_IDS.iter().any(|(pack_id, _)| *pack_id == id) {
        return Err("未知资源包。".into());
    }
    let prefix = format!("{id}/");
    let images: Vec<(&str, &[u8])> = BUILTIN
        .iter()
        .filter(|(name, _)| name.starts_with(&prefix))
        .copied()
        .collect();
    if images.is_empty() {
        return Err(BAD_PACK.into());
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let entries = [("VERSION", version.as_bytes()), ("ID", id.as_bytes())]
        .into_iter()
        .chain(images);
    for (name, data) in entries {
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

pub(crate) fn pack_path(dir: &Path, pack: &ResourcePack) -> PathBuf {
    dir.join(PACKS_DIR)
        .join(format!("{}-{}.zip", pack.id(), pack.version()))
}

fn legacy_version(dir: &Path) -> Result<Option<String>, String> {
    let Some(bytes) = read_optional_file(
        &dir.join(ACTIVE_FILE),
        MAX_BYTES,
        "无法读取已安装的资源包。",
        BAD_PACK,
    )?
    else {
        return Ok(None);
    };
    Ok(Some(parse_bundle(&bytes, None)?.version))
}

fn read_registry(dir: &Path) -> Result<Vec<ResourcePack>, String> {
    let Some(bytes) = read_optional_file(
        &dir.join(REGISTRY_FILE),
        REGISTRY_LIMIT,
        "无法读取已安装的资源清单。",
        BAD_PACK,
    )?
    else {
        return Ok(Vec::new());
    };
    let registry: Registry = serde_json::from_slice(&bytes).map_err(|_| BAD_PACK)?;
    validate_resource_packs(&registry.packs)?;
    Ok(registry.packs)
}

fn write_registry(dir: &Path, packs: &[ResourcePack]) -> Result<(), String> {
    validate_resource_packs(packs)?;
    let bytes = serde_json::to_vec_pretty(&Registry {
        packs: packs.to_vec(),
    })
    .map_err(|e| e.to_string())?;
    atomic_write(&dir.join(REGISTRY_FILE), &bytes)
}

pub fn install(dir: &Path, bytes: &[u8], expected: &str) -> Result<(), String> {
    let pack = parse_bundle(bytes, None)?;
    if pack.version != expected {
        return Err("资源版本与清单不一致。".into());
    }
    let _lock = crate::updates::lock(dir)?;
    if stable_version(expected)? <= stable_version(Resources::load(dir).version())? {
        return Err("已有相同或更高版本的资源。".into());
    }
    atomic_write(&dir.join(ACTIVE_FILE), bytes)
}

/// Install one listed pack. Every pack is verified, stored separately and merged
/// at load time; older files for the same id are removed after the registry update.
pub fn install_pack(dir: &Path, bytes: &[u8], pack: &ResourcePack) -> Result<(), String> {
    pack.validate()?;
    if bytes.len() as u64 != pack.size()
        || !pack
            .sha256()
            .eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes)))
    {
        return Err("下载不完整或校验失败，请重新检查更新。".into());
    }
    let parsed = parse_bundle(bytes, Some(pack.id()))?;
    if parsed.version != pack.version() {
        return Err("资源版本与清单不一致。".into());
    }
    let _lock = crate::updates::lock(dir)?;
    let mut registry = read_registry(dir)?;
    let current = registry
        .iter()
        .find(|entry| entry.id() == pack.id())
        .map(|entry| entry.version().to_owned())
        .or_else(|| {
            if pack.id() == DEFAULT_RESOURCE_ID {
                legacy_version(dir).ok().flatten()
            } else {
                None
            }
        })
        .unwrap_or_else(|| BUILTIN_VERSION.to_owned());
    if stable_version(pack.version())? <= stable_version(&current)? {
        return Err("已有相同或更高版本的资源。".into());
    }
    let folder = dir.join(PACKS_DIR);
    fs::create_dir_all(&folder).map_err(|_| "无法写入更新目录，请检查权限和磁盘空间。")?;
    let target = pack_path(dir, pack);
    atomic_write(&target, bytes)?;
    if let Some(existing) = registry.iter_mut().find(|entry| entry.id() == pack.id()) {
        *existing = pack.clone();
    } else {
        registry.push(pack.clone());
    }
    if let Err(error) = write_registry(dir, &registry) {
        let _ = fs::remove_file(&target);
        return Err(error);
    }
    let prefix = format!("{}-", pack.id());
    if let Ok(entries) = fs::read_dir(&folder) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && name.ends_with(".zip") && entry.path() != target {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

pub fn can_restore(dir: &Path) -> bool {
    dir.join(ACTIVE_FILE).exists() || dir.join(REGISTRY_FILE).exists()
}

pub fn restore(dir: &Path) -> Result<(), String> {
    let _lock = crate::updates::lock(dir)?;
    let legacy = dir.join(ACTIVE_FILE);
    let registry = dir.join(REGISTRY_FILE);
    let mut restored = false;
    if legacy.exists() {
        let previous = dir.join("resources.previous.zip");
        if previous.exists() {
            fs::remove_file(&previous).map_err(|_| "无法恢复内置资源，请检查目录权限。")?;
        }
        fs::rename(&legacy, &previous).map_err(|_| "无法恢复内置资源，请检查目录权限。")?;
        restored = true;
    }
    if registry.exists() {
        let previous = dir.join(REGISTRY_PREVIOUS_FILE);
        if previous.exists() {
            fs::remove_file(&previous).map_err(|_| "无法恢复内置资源，请检查目录权限。")?;
        }
        fs::rename(&registry, &previous).map_err(|_| "无法恢复内置资源，请检查目录权限。")?;
        restored = true;
    }
    if !restored {
        return Err("无法恢复内置资源，请检查目录权限。".into());
    }
    Ok(())
}

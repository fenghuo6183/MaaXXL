//! Update channels have separate release assets, version histories and install targets.
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

/// Identifier used by the legacy full bundle when no pack id is present.
pub const DEFAULT_RESOURCE_ID: &str = "resources";
pub const MAX_PACKS: usize = 16;
pub const MANIFEST_LIMIT: u64 = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Program,
    Resources,
}

/// One resource pack inside the list manifest (and inside the installed registry).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourcePack {
    id: String,
    name: String,
    version: String,
    file: String,
    size: u64,
    sha256: String,
}

impl ResourcePack {
    pub fn new(
        id: &str,
        name: &str,
        version: &str,
        file: &str,
        bytes: &[u8],
    ) -> Result<Self, String> {
        let pack = Self {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            file: file.into(),
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
        };
        pack.validate()?;
        Ok(pack)
    }

    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn file(&self) -> &str {
        &self.file
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    pub fn validate(&self) -> Result<(), String> {
        let id_ok = valid_pack_id(&self.id);
        let name_trimmed = self.name.trim();
        let name_ok = self.name == name_trimmed
            && (1..=40).contains(&self.name.chars().count())
            && !self.name.chars().any(char::is_control);
        let file_ok = (1..=64).contains(&self.file.len())
            && self.file.ends_with(".zip")
            && !self.file.starts_with('.')
            && !self.file.contains("..")
            && self
                .file
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'_' | b'-'));
        if !id_ok || !name_ok || !file_ok {
            return Err("资源清单包含无效的包标识或文件名。".into());
        }
        stable_version(&self.version)?;
        if !(1..=Channel::Resources.limit()).contains(&self.size) || !valid_sha256(&self.sha256) {
            return Err("更新清单与所选类型不符或校验信息有误。".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    kind: Channel,
    version: String,
    size: u64,
    sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

#[derive(Debug)]
pub enum Check {
    Unpublished,
    Current(Package),
    Available(Package),
    /// A resource list manifest. `available` contains only packs newer than the
    /// installed version for that same pack id.
    ResourceList {
        packages: Vec<Package>,
        available: Vec<Package>,
    },
}

#[derive(Debug)]
pub struct AutoUpdateResult {
    pub total: usize,
    pub staged: Vec<Package>,
    pub error: Option<String>,
}

pub(crate) fn stable_version(value: &str) -> Result<Version, String> {
    let parsed = Version::parse(value).map_err(|_| "版本号格式不正确。")?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() || value.len() > 20 {
        return Err("仅支持正式版本。".into());
    }
    Ok(parsed)
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|ch| ch.is_ascii_hexdigit())
}

pub(crate) fn valid_pack_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        && id
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'-' || ch == b'_')
}

pub(crate) fn validate_resource_packs(packs: &[ResourcePack]) -> Result<(), String> {
    validate_pack_list(packs)
}

fn validate_pack_list(packs: &[ResourcePack]) -> Result<(), String> {
    if packs.is_empty() || packs.len() > MAX_PACKS {
        return Err("资源清单中的资源包数量不在允许范围内。".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut files = std::collections::BTreeSet::new();
    for pack in packs {
        pack.validate()?;
        if !ids.insert(pack.id.as_str()) || !files.insert(pack.file.as_str()) {
            return Err("资源清单包含重复的包标识或文件名。".into());
        }
    }
    Ok(())
}

/// Serialize the multi-pack resources manifest used by the resources-stable release.
pub fn resources_manifest(packs: &[ResourcePack]) -> Result<Vec<u8>, String> {
    validate_pack_list(packs)?;
    #[derive(Serialize)]
    struct ListManifest<'a> {
        kind: Channel,
        packs: &'a [ResourcePack],
    }
    serde_json::to_vec_pretty(&ListManifest {
        kind: Channel::Resources,
        packs,
    })
    .map_err(|e| e.to_string())
}

enum ManifestForm {
    Single(Package),
    List(Vec<Package>),
}

fn parse_manifest(channel: Channel, data: &[u8]) -> Result<ManifestForm, String> {
    let value: serde_json::Value =
        serde_json::from_slice(data).map_err(|_| "更新清单无法读取。")?;
    let is_list = value
        .as_object()
        .is_some_and(|object| object.contains_key("packs"));
    if is_list {
        if channel != Channel::Resources {
            return Err("更新清单与所选类型不符或校验信息有误。".into());
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct ListManifest {
            kind: Channel,
            packs: Vec<ResourcePack>,
        }
        let list: ListManifest = serde_json::from_value(value).map_err(|_| "更新清单无法读取。")?;
        if list.kind != channel {
            return Err("更新清单与所选类型不符或校验信息有误。".into());
        }
        validate_pack_list(&list.packs)?;
        return Ok(ManifestForm::List(
            list.packs.into_iter().map(Package::from_pack).collect(),
        ));
    }
    let package: Package = serde_json::from_value(value).map_err(|_| "更新清单无法读取。")?;
    if package.kind != channel
        || !(1..=channel.limit()).contains(&package.size)
        || !valid_sha256(&package.sha256)
        || package.id.is_some()
        || package.name.is_some()
        || package.file.is_some()
    {
        return Err("更新清单与所选类型不符或校验信息有误。".into());
    }
    stable_version(&package.version)?;
    Ok(ManifestForm::Single(package))
}

impl Channel {
    pub fn filename(self) -> &'static str {
        match self {
            Self::Program => "MaaXXL.exe",
            Self::Resources => "MaaXXL-resources.zip",
        }
    }

    fn limit(self) -> u64 {
        match self {
            Self::Program => 128 * 1024 * 1024,
            Self::Resources => crate::resources::MAX_BYTES,
        }
    }

    #[cfg(windows)]
    fn url(self, file: &str) -> String {
        let tag = match self {
            Self::Program => "program-stable",
            Self::Resources => "resources-stable",
        };
        format!("https://github.com/fenghuo6183/MaaXXL/releases/download/{tag}/{file}")
    }

    /// Only a missing manifest represents an unpublished channel. Network failures
    /// must stay errors, even when there is no previously cached release.
    pub fn check(self, current: &str, manifest: Option<&[u8]>) -> Result<Check, String> {
        self.check_with(manifest, &|_| current.to_owned())
    }

    /// `current_for` resolves the installed version of each resource pack id. The
    /// program channel always compares against the supplied manifest with its
    /// single version result.
    pub fn check_with(
        self,
        manifest: Option<&[u8]>,
        current_for: &dyn Fn(&Package) -> String,
    ) -> Result<Check, String> {
        let Some(data) = manifest else {
            return Ok(Check::Unpublished);
        };
        match parse_manifest(self, data)? {
            ManifestForm::Single(package) => {
                let current = current_for(&package);
                if stable_version(&package.version)? > stable_version(&current)? {
                    Ok(Check::Available(package))
                } else {
                    Ok(Check::Current(package))
                }
            }
            ManifestForm::List(packages) => {
                let mut available = Vec::new();
                for package in &packages {
                    let current = current_for(package);
                    if stable_version(package.version())? > stable_version(&current)? {
                        available.push(package.clone());
                    }
                }
                Ok(Check::ResourceList {
                    packages,
                    available,
                })
            }
        }
    }

    pub fn manifest(self, version: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
        stable_version(version)?;
        if self == Self::Program && !x64_app(bytes) {
            return Err("只支持 Windows x64 程序。".into());
        }
        if !(1..=self.limit()).contains(&(bytes.len() as u64)) {
            return Err("文件大小超出允许范围。".into());
        }
        serde_json::to_vec_pretty(&Package {
            kind: self,
            version: version.into(),
            size: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
            id: None,
            name: None,
            file: None,
        })
        .map_err(|e| e.to_string())
    }
}

impl Package {
    fn from_pack(pack: ResourcePack) -> Self {
        Self {
            kind: Channel::Resources,
            version: pack.version,
            size: pack.size,
            sha256: pack.sha256,
            id: Some(pack.id),
            name: Some(pack.name),
            file: Some(pack.file),
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn digest(&self) -> &str {
        &self.sha256
    }
    pub fn pack_id(&self) -> &str {
        self.id.as_deref().unwrap_or(DEFAULT_RESOURCE_ID)
    }
    pub fn pack_name(&self) -> &str {
        self.name.as_deref().unwrap_or("资源包")
    }
    pub fn asset_file(&self) -> &str {
        self.file.as_deref().unwrap_or_else(|| self.kind.filename())
    }
    pub fn is_listed_resource(&self) -> bool {
        self.kind == Channel::Resources && self.id.is_some()
    }
    pub fn resource_pack(&self) -> Option<ResourcePack> {
        Some(ResourcePack {
            id: self.id.clone()?,
            name: self.name.clone()?,
            version: self.version.clone(),
            file: self.file.clone()?,
            size: self.size,
            sha256: self.sha256.clone(),
        })
    }

    pub fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if self.size != bytes.len() as u64
            || !self
                .sha256
                .eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes)))
        {
            return Err("下载不完整或校验失败，请重新检查更新。".into());
        }
        Ok(())
    }
}

#[cfg(windows)]
fn fetch(url: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(std::time::Duration::from_secs(
            if limit <= MANIFEST_LIMIT { 15 } else { 120 },
        )))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = agent
        .get(url)
        .call()
        .map_err(|_| "无法连接 GitHub，请检查网络后重试。")?;
    match response.status().as_u16() {
        200 => response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map(Some)
            .map_err(|_| "下载中断或文件过大，请稍后重试。".into()),
        404 => Ok(None),
        code => Err(format!("更新服务返回 HTTP {code}，请稍后重试。")),
    }
}

#[cfg(windows)]
impl Channel {
    pub fn check_online(self, current: &str) -> Result<Check, String> {
        self.check_online_with(&|_| current.to_owned())
    }

    pub fn check_online_with(
        self,
        current_for: &dyn Fn(&Package) -> String,
    ) -> Result<Check, String> {
        let limit = match self {
            Channel::Program => 4096,
            Channel::Resources => MANIFEST_LIMIT,
        };
        let data = fetch(&self.url(self.manifest_name()), limit)?;
        self.check_with(data.as_deref(), current_for)
    }
}

#[cfg(windows)]
impl Package {
    pub fn download(&self) -> Result<Vec<u8>, String> {
        fetch(&self.kind.url(self.asset_file()), self.size)?
            .ok_or_else(|| "更新文件暂不可用，请稍后重新检查。".into())
    }
}

/// Download and stage every newer pack in `check`. Each pack is independently
/// verified and installed, so a failure later never invalidates an earlier pack.
pub fn stage_available<F>(dir: &Path, check: Check, mut fetch: F) -> AutoUpdateResult
where
    F: FnMut(&Package) -> Result<Vec<u8>, String>,
{
    let (total, packages, show_name) = match check {
        Check::Unpublished => (0, Vec::new(), false),
        Check::Current(_) => (1, Vec::new(), false),
        Check::Available(package) => (1, vec![package], false),
        Check::ResourceList {
            packages,
            available,
        } => (packages.len(), available, true),
    };
    let mut result = AutoUpdateResult {
        total,
        staged: Vec::new(),
        error: None,
    };
    let mut errors = Vec::new();
    for package in packages {
        let staged = fetch(&package).and_then(|bytes| package.stage(dir, &bytes).map(|_| ()));
        match staged {
            Ok(()) => result.staged.push(package),
            Err(error) => {
                if show_name {
                    errors.push(format!("{}：{error}", package.pack_name()));
                } else {
                    errors.push(error);
                }
            }
        }
    }
    if !errors.is_empty() {
        result.error = Some(errors.join("；"));
    }
    result
}

/// Startup background check for the resources channel only. The program EXE is
/// never replaced automatically; only verified resource packs are staged.
#[cfg(windows)]
pub fn auto_update_resources(dir: &Path) -> AutoUpdateResult {
    let loaded = crate::resources::activate(Some(dir));
    let current_for = |package: &Package| loaded.pack_version(package.pack_id()).to_owned();
    match Channel::Resources.check_online_with(&current_for) {
        Ok(check) => stage_available(dir, check, |package| package.download()),
        Err(error) => AutoUpdateResult {
            total: 0,
            staged: Vec::new(),
            error: Some(error),
        },
    }
}

pub(crate) fn lock(dir: &Path) -> Result<fs::File, String> {
    let err = "无法写入更新目录，请检查权限和磁盘空间。";
    fs::create_dir_all(dir).map_err(|_| err)?;
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("update.lock"))
        .map_err(|_| err)?;
    file.try_lock()
        .map_err(|_| "另一个窗口正在更新，请稍后重试。")?;
    Ok(file)
}

// Work on the destination volume so rename never exposes a partially written pack.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp).map_err(|_| "无法创建更新临时文件。")?;
    let write = || -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if fs::read(&temp)? != bytes {
            return Err(std::io::Error::other("更新文件回读不一致"));
        }
        fs::rename(&temp, path)
    };
    write().map_err(|_| {
        let _ = fs::remove_file(&temp);
        "更新未写入，请检查磁盘空间和目录权限。".into()
    })
}

impl Channel {
    pub fn manifest_name(self) -> &'static str {
        match self {
            Self::Program => "program.json",
            Self::Resources => "resources.json",
        }
    }

    pub fn check_local(self, current: &str, path: &Path) -> Result<Check, String> {
        self.check_local_with(path, &|_| current.to_owned())
    }

    pub fn check_local_with(
        self,
        path: &Path,
        current_for: &dyn Fn(&Package) -> String,
    ) -> Result<Check, String> {
        let manifest = path.with_file_name(self.manifest_name());
        let limit = match self {
            Channel::Program => 4096,
            Channel::Resources => MANIFEST_LIMIT,
        };
        let bytes = read_limited(&manifest, limit)
            .map_err(|_| format!("请将 {} 与更新文件放在同一目录。", self.manifest_name()))?;
        self.check_with(Some(&bytes), current_for)
    }
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|_| "无法打开更新文件。")?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取更新文件失败。")?;
    if bytes.len() as u64 > limit {
        return Err("更新文件比清单记录的大。".into());
    }
    Ok(bytes)
}

fn x64_app(bytes: &[u8]) -> bool {
    let Some(offset) = bytes.get(60..64) else {
        return false;
    };
    let start = u32::from_le_bytes(offset.try_into().unwrap()) as usize;
    bytes.starts_with(b"MZ")
        && bytes.get(start..start + 6) == Some(b"PE\0\0\x64\x86")
        && bytes.get(start + 23).is_some_and(|flags| flags & 0x20 == 0)
        && bytes.get(start + 24..start + 26) == Some(b"\x0b\x02")
}

impl Package {
    pub fn read_local(&self, path: &Path) -> Result<Vec<u8>, String> {
        read_limited(path, self.size)
    }

    pub fn stage(&self, dir: &Path, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
        self.verify(bytes)?;
        match self.kind {
            Channel::Resources => {
                if let Some(pack) = self.resource_pack() {
                    crate::resources::install_pack(dir, bytes, &pack)?;
                    Ok(crate::resources::pack_path(dir, &pack))
                } else {
                    crate::resources::install(dir, bytes, &self.version)?;
                    Ok(dir.join(crate::resources::ACTIVE_FILE))
                }
            }
            Channel::Program => {
                if !x64_app(bytes) {
                    return Err("更新文件不是 Windows x64 应用。".into());
                }
                let _lock = lock(dir)?;
                let folder = dir.join("versions").join(&self.version);
                fs::create_dir_all(&folder).map_err(|_| "无法创建新版目录。")?;
                let target = folder.join(self.kind.filename());
                if target.try_exists().map_err(|_| "无法访问新版目录。")? {
                    self.verify(&read_limited(&target, self.size)?)
                        .map_err(|_| "同版本目录已有其他文件，已保留原文件。")?;
                } else {
                    atomic_write(&target, bytes)?;
                }
                Ok(target)
            }
        }
    }
}

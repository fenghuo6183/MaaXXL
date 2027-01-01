//! Update channels have separate release assets, version histories and install targets.
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Program,
    Resources,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    kind: Channel,
    version: String,
    size: u64,
    sha256: String,
}

#[derive(Debug)]
pub enum Check {
    Unpublished,
    Current(Package),
    Available(Package),
}

pub(crate) fn stable_version(value: &str) -> Result<Version, String> {
    let parsed = Version::parse(value).map_err(|_| "版本号格式不正确。")?;
    if !parsed.pre.is_empty() || !parsed.build.is_empty() || value.len() > 20 {
        return Err("仅支持正式版本。".into());
    }
    Ok(parsed)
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
        let Some(data) = manifest else {
            return Ok(Check::Unpublished);
        };
        let package: Package = serde_json::from_slice(data).map_err(|_| "更新清单无法读取。")?;
        if package.kind != self
            || !(1..=self.limit()).contains(&package.size)
            || package.sha256.len() != 64
            || !package.sha256.bytes().all(|ch| ch.is_ascii_hexdigit())
        {
            return Err("更新清单与所选类型不符或校验信息有误。".into());
        }
        if stable_version(&package.version)? > stable_version(current)? {
            Ok(Check::Available(package))
        } else {
            Ok(Check::Current(package))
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
        })
        .map_err(|e| e.to_string())
    }
}

impl Package {
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn size(&self) -> u64 {
        self.size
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
        .timeout_global(Some(std::time::Duration::from_secs(if limit <= 4096 {
            15
        } else {
            120
        })))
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
        let data = fetch(&self.url(self.manifest_name()), 4096)?;
        self.check(current, data.as_deref())
    }
}

#[cfg(windows)]
impl Package {
    pub fn download(&self) -> Result<Vec<u8>, String> {
        fetch(&self.kind.url(self.kind.filename()), self.size)?
            .ok_or_else(|| "更新文件暂不可用，请稍后重新检查。".into())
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
        let manifest = path.with_file_name(self.manifest_name());
        let bytes = read_limited(&manifest, 4096)
            .map_err(|_| format!("请将 {} 与更新文件放在同一目录。", self.manifest_name()))?;
        self.check(current, Some(&bytes))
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
                crate::resources::install(dir, bytes, &self.version)?;
                Ok(dir.join(crate::resources::ACTIVE_FILE))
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

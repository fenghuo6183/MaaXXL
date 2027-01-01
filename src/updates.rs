//! Update channels have separate release assets, version histories and install targets.
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
    Current,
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
            Self::Resources => 16 * 1024 * 1024,
        }
    }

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
            Ok(Check::Current)
        }
    }

    pub fn manifest(self, version: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
        stable_version(version)?;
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
        let data = fetch(&self.url("manifest.json"), 4096)?;
        self.check(current, data.as_deref())
    }
}

#[cfg(windows)]
impl Package {
    pub fn download(&self) -> Result<Vec<u8>, String> {
        let data = fetch(&self.kind.url(self.kind.filename()), self.size)?
            .ok_or("更新文件暂不可用，请稍后重新检查。")?;
        self.verify(&data)?;
        Ok(data)
    }
}

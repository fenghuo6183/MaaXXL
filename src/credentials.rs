//! Locally saved account/password for the native XXL login form.
//! Credentials are encrypted with Windows DPAPI (current user only).
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DPAPI_ENTROPY: &[u8] = b"MaaXXL-login-credentials-v1";
const MAX_SAVED_BYTES: u64 = 64 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    pub account: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("account", &self.account)
            .field("password", &"***")
            .finish()
    }
}

impl Credentials {
    pub fn validate(&self) -> Result<(), String> {
        if self.account.is_empty()
            || self.account.chars().count() > 128
            || !self.account.bytes().all(|b| (0x21..=0x7e).contains(&b))
        {
            return Err("账号不能为空，且仅支持不含空格的半角字母、数字和符号。".into());
        }
        let password = self.password.as_bytes();
        if !(8..=20).contains(&password.len())
            || !password.iter().all(|b| (0x21..=0x7e).contains(b))
            || !password.iter().any(u8::is_ascii_alphabetic)
            || !password.iter().any(u8::is_ascii_digit)
        {
            return Err("密码需为 8~20 位英数混合，可含符号，不含空格。".into());
        }
        Ok(())
    }
}

pub fn default_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .ok_or("无法确定本机 LOCALAPPDATA 目录，无法保存账号密码。")?;
    Ok(PathBuf::from(base).join("MaaXXL").join("credentials.dat"))
}

pub fn save_default(credentials: &Credentials) -> Result<PathBuf, String> {
    let path = default_path()?;
    save_to(&path, credentials)?;
    Ok(path)
}

pub fn load_default() -> Result<Option<Credentials>, String> {
    load_from(&default_path()?)
}

pub fn save_to(path: &Path, credentials: &Credentials) -> Result<(), String> {
    credentials.validate()?;
    let plain = serde_json::to_vec(credentials).map_err(|e| format!("无法序列化账号密码：{e}"))?;
    let sealed = protect(&plain, DPAPI_ENTROPY)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("无法创建账号密码所在目录：{e}"))?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("credentials.dat");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, &sealed).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("无法写入账号密码文件：{e}")
    })?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("无法保存账号密码文件：{e}"));
    }
    Ok(())
}

pub fn load_from(path: &Path) -> Result<Option<Credentials>, String> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法读取账号密码文件：{e}")),
    };
    if meta.len() > MAX_SAVED_BYTES {
        return Err("账号密码文件过大或已损坏，请重新保存。".into());
    }
    let sealed = fs::read(path).map_err(|e| format!("无法读取账号密码文件：{e}"))?;
    let plain = unprotect(&sealed, DPAPI_ENTROPY)?;
    let credentials: Credentials = serde_json::from_slice(&plain)
        .map_err(|_| "保存的账号密码数据无法解析，请重新保存。".to_string())?;
    credentials
        .validate()
        .map_err(|_| "保存的账号密码数据无效，请重新保存。".to_string())?;
    Ok(Some(credentials))
}

#[cfg(windows)]
fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
    };
    let mut input = plain.to_vec();
    let mut salt = entropy.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let ent_blob = CRYPT_INTEGER_BLOB {
        cbData: salt.len() as u32,
        pbData: salt.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: All blobs point to live buffers for the duration of the call; the returned blob is owned by DPAPI.
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            std::ptr::null(),
            &ent_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(format!(
            "Windows DPAPI 加密失败（错误码 {}）。",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: DPAPI filled out.pbData with out.cbData readable bytes.
    let data = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    // SAFETY: The buffer was allocated by DPAPI and is no longer needed.
    unsafe { LocalFree(out.pbData as _) };
    Ok(data)
}

#[cfg(windows)]
fn unprotect(sealed: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let mut input = sealed.to_vec();
    let mut salt = entropy.to_vec();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_mut_ptr(),
    };
    let ent_blob = CRYPT_INTEGER_BLOB {
        cbData: salt.len() as u32,
        pbData: salt.as_mut_ptr(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: All blobs point to live buffers during the call; ppszDataDescr is optional and null.
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            &ent_blob,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(
            "无法解密已保存的账号密码（仅当前 Windows 用户可解密），请在“日常”页重新填写并保存。"
                .to_string(),
        );
    }
    // SAFETY: DPAPI filled out.pbData with out.cbData readable bytes.
    let data = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
    // SAFETY: The buffer was allocated by DPAPI and is no longer needed.
    unsafe { LocalFree(out.pbData as _) };
    Ok(data)
}

#[cfg(not(windows))]
fn protect(_plain: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, String> {
    Err("账号密码加密保存仅在 Windows 上可用。".into())
}

#[cfg(not(windows))]
fn unprotect(_sealed: &[u8], _entropy: &[u8]) -> Result<Vec<u8>, String> {
    Err("账号密码加密保存仅在 Windows 上可用。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "maaxxl-credentials-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir.join("credentials.dat")
    }

    fn good() -> Credentials {
        Credentials {
            account: "user@example.com".into(),
            password: "Abcd1234!".into(),
        }
    }

    #[test]
    fn validate_enforces_account_and_password_rules() {
        assert!(good().validate().is_ok());
        assert!(Credentials {
            account: "".into(),
            password: "Abcd1234".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "a b".into(),
            password: "Abcd1234".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "ok".into(),
            password: "abc1234".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "ok".into(),
            password: "abcdefgh".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "ok".into(),
            password: "12345678".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "ok".into(),
            password: "Abcd 1234".into()
        }
        .validate()
        .is_err());
        assert!(Credentials {
            account: "ok".into(),
            password: "Abcd12345678901234567".into()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn missing_file_loads_as_none() {
        let path = temp_path("missing");
        assert_eq!(load_from(&path).unwrap(), None);
    }

    #[cfg(windows)]
    #[test]
    fn saved_credentials_roundtrip_encrypted_with_dpapi() {
        let path = temp_path("roundtrip");
        let creds = good();
        save_to(&path, &creds).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(!raw
            .windows(creds.password.len())
            .any(|w| w == creds.password.as_bytes()));
        assert!(!raw
            .windows(creds.account.len())
            .any(|w| w == creds.account.as_bytes()));
        assert_eq!(load_from(&path).unwrap(), Some(creds));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn tampered_saved_credentials_are_rejected() {
        let path = temp_path("tampered");
        save_to(&path, &good()).unwrap();
        let mut raw = fs::read(&path).unwrap();
        raw[0] ^= 0xff;
        fs::write(&path, raw).unwrap();
        assert!(load_from(&path).is_err());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}

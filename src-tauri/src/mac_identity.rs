use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use std::{path::{Path, PathBuf}, process::Command};

use crate::model::Result;

pub const APP_ID: &str = "app.xapi.desktop";
pub const HELPER_ID: &str = "app.xapi.desktop.storage-v1";
pub const HELPER_NAME: &str = "x-api-storage-helper";
pub const IDENTITY_FILE: &str = "storage-identity-v1.json";
pub const IDENTITY_SIG: &str = "storage-identity-v1.json.sig";
const PURPOSE: &str = "app.xapi.desktop.storage-client-v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    purpose: String,
    pub version: String,
    pub hashes: Vec<String>,
}

pub fn verify(record: &[u8], signature: &[u8]) -> Result<Identity> {
    let error = "存储助手无法验证此版本的发布签名";
    if record.len() > 4096 || signature.len() > 4096 {
        return Err(error.into());
    }
    let key = match option_env!("XAPI_UPDATE_PUBLIC_KEY") {
        Some(key) if !key.is_empty() => key.to_owned(),
        _ => serde_json::from_str::<serde_json::Value>(include_str!("../tauri.conf.json"))
            .map_err(|_| error)?["plugins"]["updater"]["pubkey"]
            .as_str().ok_or(error)?.to_owned(),
    };
    let key = PublicKey::decode(&decode(&key).ok_or(error)?).map_err(|_| error)?;
    let sig_text = std::str::from_utf8(signature).map_err(|_| error)?;
    let signature = Signature::decode(&decode(sig_text).ok_or(error)?).map_err(|_| error)?;
    key.verify(record, &signature, true).map_err(|_| error)?;
    let record: Identity = serde_json::from_slice(record).map_err(|_| error)?;
    let version = format!("version:{}", record.version);
    if record.purpose != PURPOSE || record.hashes.is_empty() || record.hashes.len() > 2
        || !record.hashes.iter().all(|hash| valid_hash(hash))
        || !signature.trusted_comment().split('\t').any(|field| field == version)
    {
        return Err(error.into());
    }
    Ok(record)
}

fn decode(value: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(value.trim()).ok()?).ok()
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn requirement(id: &str, hashes: &[String]) -> String {
    let hashes = hashes.iter().map(|hash| format!(r#"cdhash H"{hash}""#))
        .collect::<Vec<_>>().join(" or ");
    format!(r#"identifier "{id}" and ({hashes})"#)
}

pub fn code_hash(path: &Path) -> Result<String> {
    let output = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4"])
        .arg(path).output().map_err(|_| "无法读取应用签名")?;
    if !output.status.success() {
        return Err("无法读取应用签名".into());
    }
    String::from_utf8_lossy(&output.stderr).lines()
        .find_map(|line| line.strip_prefix("CDHash="))
        .filter(|hash| valid_hash(hash))
        .map(str::to_owned).ok_or_else(|| "应用的代码签名不完整".into())
}

pub fn test_namespace() -> Option<&'static str> {
    option_env!("XAPI_STORAGE_TEST_NAMESPACE").filter(|name| !name.is_empty())
}

pub fn home() -> Result<PathBuf> {
    // getpwuid identifies the login account independently of a caller's HOME.
    let mut entry = unsafe { std::mem::zeroed() };
    let mut buffer = vec![0_u8; 4096];
    let mut found = std::ptr::null_mut();
    let status = unsafe {
        libc::getpwuid_r(libc::getuid(), &mut entry, buffer.as_mut_ptr().cast(), buffer.len(), &mut found)
    };
    if status != 0 || found.is_null() || entry.pw_dir.is_null() {
        return Err("无法定位当前用户目录".into());
    }
    use std::os::unix::ffi::OsStrExt;
    let bytes = unsafe { std::ffi::CStr::from_ptr(entry.pw_dir) }.to_bytes();
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

pub fn data_directory() -> Result<PathBuf> {
    let home = home()?.join("Library/Application Support");
    Ok(match test_namespace() {
        Some(name) => home.join(name),
        None => home.join(APP_ID),
    })
}

pub fn service_name() -> String {
    test_namespace().map_or_else(|| HELPER_ID.to_owned(), |name| format!("{HELPER_ID}.{name}"))
}

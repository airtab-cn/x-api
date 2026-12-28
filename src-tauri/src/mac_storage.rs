use crate::{
    mac_identity::{self as identity, HELPER_ID, HELPER_NAME, IDENTITY_FILE, IDENTITY_SIG},
    model::Result,
    storage_api::{self, Message, Operation},
};
use serde::de::DeserializeOwned;
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::{fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt}, io::AsRawFd},
    path::{Path, PathBuf},
    process::Command,
};

unsafe extern "C" {
    fn xapi_storage_call(
        service: *const std::ffi::c_char,
        requirement: *const std::ffi::c_char,
        input: *const u8,
        input_len: usize,
        timeout_secs: u64,
        output: *mut *mut u8,
        output_len: *mut usize,
    ) -> i32;
}

pub struct Client {
    service: CString,
    requirement: CString,
}

impl Client {
    pub fn open(directory: &Path, resources: &Path, version: &str, prompt: bool) -> Result<Self> {
        let data = identity::data_directory()?;
        if identity::test_namespace().is_none() && data != directory {
            return Err("存储助手与 x-api 的数据目录不一致".into());
        }
        let binary = std::env::current_exe().map_err(|_| "无法定位 x-api")?;
        let app_bundle = binary.ancestors().find(|parent| parent.extension().is_some_and(|ext| ext == "app"))
            .ok_or("请从 x-api.app 打开应用")?;
        let valid = Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"])
            .arg(app_bundle).output().map_err(|_| "无法验证 x-api 应用签名")?;
        if !valid.status.success() {
            return Err("x-api 应用签名校验失败，请重新安装发布包".into());
        }
        let helper = binary.with_file_name(HELPER_NAME);
        let helper_hash = identity::code_hash(&helper)?;
        let client = Self {
            service: CString::new(identity::service_name()).map_err(|_| "存储服务名无效")?,
            requirement: CString::new(identity::requirement(HELPER_ID, &[helper_hash.clone()]))
                .map_err(|_| "存储助手签名无效")?,
        };
        if client.ask::<()>(Message::Ping, 3).is_err() {
            let folder = data.join("storage-helper-v1");
            fs::create_dir_all(&data).map_err(|_| "无法创建本地数据目录")?;
            match fs::DirBuilder::new().mode(0o700).create(&folder) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(_) => return Err("无法创建存储助手目录".into()),
            }
            let _lock = service_lock(&folder.join("installation.lock"))?;
            if client.ask::<()>(Message::Ping, 3).is_err() {
                let installed = folder.join(HELPER_NAME);
                if installed.exists() {
                    if identity::code_hash(&installed)? != helper_hash {
                        return Err("存储助手与安装包中的固定版本不一致".into());
                    }
                } else {
                    write_atomic(&installed, &fs::read(&helper).map_err(|_| "无法安装存储助手")?, 0o700)?;
                }
                let hash = identity::code_hash(&binary)?;
                let (record, signature) = signed_identity(&folder, resources, version, &hash)?;
                register(&folder, &installed, &record, &signature)?;
                client.ask::<()>(Message::Ping, 8)?;
            }
        }
        client.ask::<()>(Message::Open { prompt }, if prompt { 180 } else { 15 })?;
        Ok(client)
    }

    pub fn call<T: DeserializeOwned>(&self, operation: Operation) -> Result<T> {
        self.ask(Message::Run(Box::new(operation)), 240)
    }

    fn ask<T: DeserializeOwned>(&self, message: Message, timeout: u64) -> Result<T> {
        let input = zeroize::Zeroizing::new(serde_json::to_vec(&message).map_err(|_| "无法编码本地存储操作")?);
        let mut output = std::ptr::null_mut();
        let mut length = 0;
        let status = unsafe {
            xapi_storage_call(
                self.service.as_ptr(), self.requirement.as_ptr(), input.as_ptr(), input.len(),
                timeout, &mut output, &mut length,
            )
        };
        if status != 0 {
            return Err("无法连接本地存储助手".into());
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(output, length) };
        let response = storage_api::decode(bytes);
        use zeroize::Zeroize;
        bytes.zeroize();
        unsafe { libc::free(output.cast()) };
        response
    }
}

fn service_lock(path: &Path) -> Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true)
        .mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)
        .map_err(|_| "无法初始化存储助手安装锁")?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err("无法锁定存储助手安装状态".into());
    }
    Ok(file)
}

fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    use std::io::Write;
    let directory = path.parent().ok_or("无法定位存储助手目录")?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(|_| "无法写入存储助手文件")?;
    temporary.as_file().set_permissions(fs::Permissions::from_mode(mode))
        .map_err(|_| "无法配置存储助手权限")?;
    temporary.write_all(bytes).map_err(|_| "无法保存存储助手文件")?;
    temporary.persist(path).map_err(|_| "无法保存存储助手文件")?;
    Ok(())
}

fn signed_identity(folder: &Path, resources: &Path, version: &str, hash: &str) -> Result<(PathBuf, PathBuf)> {
    let record = folder.join(format!("{hash}.json"));
    let signature = folder.join(format!("{hash}.json.sig"));
    let matches = |bytes: &[u8], sig: &[u8]| -> Result<()> {
        let signed = identity::verify(bytes, sig)?;
        if signed.version != version || !signed.hashes.iter().any(|signed_hash| signed_hash == hash) {
            return Err("应用与发布签名记录不一致".into());
        }
        Ok(())
    };
    if let (Ok(bytes), Ok(sig)) = (read_small(&record), read_small(&signature)) {
        if matches(&bytes, &sig).is_ok() {
            return Ok((record, signature));
        }
    }
    let bytes = read_small(&resources.join(IDENTITY_FILE))?;
    let sig = read_small(&resources.join(IDENTITY_SIG))?;
    matches(&bytes, &sig)?;
    write_atomic(&record, &bytes, 0o600)?;
    write_atomic(&signature, &sig, 0o600)?;
    Ok((record, signature))
}

fn read_small(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path).map_err(|_| "找不到存储助手发布签名")?
        .take(4097).read_to_end(&mut bytes).map_err(|_| "无法读取存储助手发布签名")?;
    Ok(bytes)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "PascalCase")]
struct Agent {
    label: String,
    program_arguments: Vec<PathBuf>,
    mach_services: std::collections::BTreeMap<String, bool>,
}

fn register(folder: &Path, helper: &Path, record: &Path, signature: &Path) -> Result<()> {
    let service = identity::service_name();
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let target = format!("{domain}/{service}");
    let agent = Agent {
        label: service.clone(),
        program_arguments: vec![helper.into(), record.into(), signature.into()],
        mach_services: std::collections::BTreeMap::from([(service.clone(), true)]),
    };
    let path = folder.join(format!("{service}.plist"));
    let mut xml = Vec::new();
    plist::to_writer_xml(&mut xml, &agent).map_err(|_| "无法编码存储助手启动项")?;
    write_atomic(&path, &xml, 0o600)?;
    let _ = Command::new("/bin/launchctl").args(["bootout", &target]).output();
    let start = Command::new("/bin/launchctl").args(["bootstrap", &domain]).arg(&path)
        .output().map_err(|_| "无法注册存储助手")?;
    if !start.status.success() {
        return Err("macOS 未能启动本地存储助手".into());
    }
    Ok(())
}

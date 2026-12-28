#![cfg_attr(target_os = "macos", allow(dead_code))]

#[cfg(target_os = "macos")]
mod backup;
#[cfg(target_os = "macos")]
mod http;
#[cfg(target_os = "macos")]
mod mac_identity;
#[cfg(target_os = "macos")]
mod model;
#[cfg(target_os = "macos")]
mod rules;
#[cfg(target_os = "macos")]
mod storage_api;
#[cfg(target_os = "macos")]
mod store;

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod service {
    use crate::{
        mac_identity as identity,
        model::Result,
        storage_api::{self, Message},
        store,
    };
    use std::{ffi::{c_char, c_void, CString}, path::PathBuf, sync::Mutex};

    unsafe extern "C" {
        fn xapi_storage_serve(
            name: *const c_char,
            requirement: *const c_char,
            handler: unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void),
            context: *mut c_void,
        ) -> i32;
        fn xapi_storage_reply(reply: *mut c_void, data: *const u8, len: usize);
    }

    struct State {
        store: Mutex<Option<store::Store>>,
        database: PathBuf,
    }

    impl State {
        fn handle(&self, input: &[u8]) -> Result<Vec<u8>> {
            let request = serde_json::from_slice(input).map_err(|_| "无法识别本地存储操作")?;
            if matches!(request, Message::Ping) {
                return encode(Ok(()));
            }
            let mut store = self.store.lock().map_err(|_| "本地存储助手暂不可用")?;
            match request {
                Message::Ping => encode(Ok(())),
                Message::Open { prompt } => {
                    if store.is_none() {
                        *store = Some(store::Store::open(&self.database, prompt)?);
                    }
                    encode(Ok(()))
                }
                Message::Run(operation) => {
                    let store = store.as_ref().ok_or("本地存储尚未打开")?;
                    Ok(storage_api::execute(store, *operation))
                }
            }
        }
    }

    fn encode(result: Result<()>) -> Result<Vec<u8>> {
        serde_json::to_vec(&result).map_err(|_| "无法编码本地存储响应".into())
    }

    unsafe extern "C" fn handle(context: *mut c_void, input: *const u8, length: usize, reply: *mut c_void) {
        let state = unsafe { &*context.cast::<State>() };
        let input = unsafe { std::slice::from_raw_parts(input, length) };
        if let Ok(response) = state.handle(input).or_else(|error| encode(Err(error))) {
            let response = zeroize::Zeroizing::new(response);
            unsafe { xapi_storage_reply(reply, response.as_ptr(), response.len()) };
        }
    }

    pub fn run() -> Result<()> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let [record, signature] = args.as_slice() else {
            return Err("缺少存储客户端的发布签名".into());
        };
        use std::io::Read;
        let read = |path: &std::ffi::OsStr| -> Result<Vec<u8>> {
            let mut bytes = Vec::new();
            std::fs::File::open(path).and_then(|file| file.take(4097).read_to_end(&mut bytes))
                .map_err(|_| "无法读取存储客户端的发布签名")?;
            Ok(bytes)
        };
        let record = identity::verify(&read(record)?, &read(signature)?)?;
        let requirement = CString::new(identity::requirement(identity::APP_ID, &record.hashes))
            .map_err(|_| "存储客户端身份无效")?;
        let name = CString::new(identity::service_name()).map_err(|_| "存储服务名无效")?;
        let state = Box::new(State {
            store: Mutex::new(None),
            database: identity::data_directory()?.join("workspace.db"),
        });
        let state = Box::into_raw(state);
        unsafe { xapi_storage_serve(name.as_ptr(), requirement.as_ptr(), handle, state.cast()) };
        drop(unsafe { Box::from_raw(state) });
        Err("无法启动存储助手的 XPC 服务".into())
    }
}

#[cfg(target_os = "macos")]
fn main() {
    if let Err(error) = service::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

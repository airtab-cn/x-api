use crate::model::Result;
use serde::Serialize;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Default)]
pub struct InstallLock(tokio::sync::Mutex<()>);

#[derive(Serialize)]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
enum Progress {
    Downloading { loaded: usize, total: Option<u64> },
    Installing,
}

async fn fetch(app: &AppHandle) -> Result<Option<Update>> {
    let mut builder = app.updater_builder().timeout(Duration::from_secs(20));
    if let (Some(url), Some(key)) = (
        option_env!("XAPI_UPDATE_ENDPOINT").filter(|url| url.starts_with("https://")),
        option_env!("XAPI_UPDATE_PUBLIC_KEY").filter(|key| !key.is_empty()),
    ) {
        builder = builder
            .pubkey(key)
            .endpoints(vec![url.parse().map_err(|_| "更新源地址无效")?])
            .map_err(|_| "更新源地址无效")?;
    }
    builder
        .build()
        .map_err(|_| "无法初始化更新")?
        .check()
        .await
        .map_err(|_| "无法检查更新，请检查网络后再试".into())
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<UpdateInfo>> {
    Ok(fetch(&app).await?.map(|update| UpdateInfo {
        version: update.version,
        notes: update.body,
    }))
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    lock: State<'_, InstallLock>,
    version: String,
) -> Result<()> {
    let _installing = lock.0.try_lock().map_err(|_| "已经在安装更新")?;
    let mut update = fetch(&app)
        .await?
        .filter(|update| update.version == version)
        .ok_or("更新版本已变化，请重新检查")?;
    update.timeout = Some(Duration::from_secs(600));
    let mut loaded = 0usize;
    update
        .download_and_install(
            |chunk, total| {
                loaded = loaded.saturating_add(chunk);
                let _ = app.emit("update-progress", Progress::Downloading { loaded, total });
            },
            || {
                let _ = app.emit("update-progress", Progress::Installing);
            },
        )
        .await
        .map_err(|_| "更新下载、签名校验或安装失败，请重试")?;

    #[cfg(not(target_os = "windows"))]
    app.restart();
    #[cfg(target_os = "windows")]
    Ok(())
}

mod backup;
mod http;
mod model;
mod rules;
mod store;
mod storage_api;
#[cfg(all(target_os = "macos", not(debug_assertions)))]
mod mac_storage;
#[cfg(all(target_os = "macos", not(debug_assertions)))]
mod mac_identity;
mod updater;

use model::*;
use storage_api::Operation;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};
use tauri::{Emitter, Manager, State};
use tokio::sync::oneshot;

type Pending = Mutex<HashMap<String, oneshot::Sender<()>>>;

#[derive(Default)]
struct Workspace {
    store: OnceLock<Arc<Storage>>,
    opening: tokio::sync::Mutex<()>,
    clients: http::Clients,
    pending: Pending,
}
#[cfg(all(target_os = "macos", not(debug_assertions)))]
type Storage = mac_storage::Client;
#[cfg(not(all(target_os = "macos", not(debug_assertions))))]
type Storage = store::Store;

#[cfg(not(all(target_os = "macos", not(debug_assertions))))]
impl store::Store {
    fn call<T: serde::de::DeserializeOwned>(&self, operation: Operation) -> Result<T> {
        storage_api::decode(&storage_api::execute(self, operation))
    }
}

impl Workspace {
    fn store(&self) -> Result<&Storage> {
        self.store.get().map(Arc::as_ref).ok_or_else(|| "本地存储尚未打开".into())
    }

    fn shared_store(&self) -> Result<Arc<Storage>> {
        self.store.get().cloned().ok_or_else(|| "本地存储尚未打开".into())
    }

    async fn open_store(&self, app: &tauri::AppHandle, allow_keychain_prompt: bool) -> Result<()> {
        if self.store.get().is_some() {
            return Ok(());
        }
        let _opening = self.opening.try_lock().map_err(|_| "正在打开存储，请先完成已有的系统授权")?;
        if self.store.get().is_some() {
            return Ok(());
        }
        let directory = app.path().app_local_data_dir().map_err(|_| "无法定位本地数据目录")?;
        #[cfg(all(target_os = "macos", not(debug_assertions)))]
        let store = {
            let resources = app.path().resource_dir().map_err(|_| "无法定位应用资源")?;
            let version = app.package_info().version.to_string();
            background(move || Storage::open(&directory, &resources, &version, allow_keychain_prompt)).await?
        };
        #[cfg(not(all(target_os = "macos", not(debug_assertions))))]
        let store = background(move || {
            std::fs::create_dir_all(&directory).map_err(|_| "无法创建本地数据目录")?;
            Storage::open(&directory.join("workspace.db"), allow_keychain_prompt)
        }).await?;
        self.store.set(Arc::new(store)).map_err(|_| "本地存储已经打开".into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Initial {
    projects: Vec<Project>,
    has_root_requests: bool,
    preferences: Preferences,
    version: String,
    repository: Option<&'static str>,
}

#[tauri::command]
async fn initial(
    app: tauri::AppHandle,
    state: State<'_, Workspace>,
    allow_keychain_prompt: Option<bool>,
) -> Result<Initial> {
    state.open_store(&app, allow_keychain_prompt.unwrap_or(false)).await?;
    let store = state.shared_store()?;
    let data: storage_api::Initial = background(move || store.call(Operation::Initial)).await?;
    let initial = Initial {
        projects: data.projects,
        has_root_requests: data.has_root_requests,
        preferences: data.preferences,
        version: app.package_info().version.to_string(),
        repository: option_env!("XAPI_REPOSITORY")
            .filter(|url| url.starts_with("https://github.com/"))
            .or(Some("https://github.com/airtab-cn/x-api")),
    };
    apply_window_theme(&app, initial.preferences.appearance.theme);
    Ok(initial)
}

#[tauri::command]
fn list_requests(
    state: State<'_, Workspace>,
    project_id: Option<String>,
    query: String,
    offset: u32,
    tag_id: Option<String>,
) -> Result<Vec<RequestRow>> {
    state.store()?.call(Operation::ListRequests(project_id, query, offset, tag_id))
}

#[tauri::command]
fn load_request(state: State<'_, Workspace>, id: String) -> Result<Request> {
    state.store()?.call(Operation::LoadRequest(id))
}

#[tauri::command]
fn save_project(state: State<'_, Workspace>, project: Project) -> Result<()> {
    state.store()?.call(Operation::SaveProject(project))
}

#[tauri::command]
fn save_request(state: State<'_, Workspace>, request: Request) -> Result<()> {
    state.store()?.call(Operation::SaveRequest(request))
}

#[tauri::command]
fn delete_project(state: State<'_, Workspace>, id: String) -> Result<()> {
    state.store()?.call(Operation::DeleteProject(id))
}

#[tauri::command]
fn delete_request(state: State<'_, Workspace>, id: String) -> Result<()> {
    state.store()?.call(Operation::DeleteRequest(id))
}

#[tauri::command]
fn save_preferences(
    app: tauri::AppHandle,
    state: State<'_, Workspace>,
    preferences: Preferences,
    background: Option<String>,
) -> Result<()> {
    let mode = preferences.appearance.theme;
    let mode_changed: bool = state.store()?.call(Operation::SavePreferences(preferences, background))?;
    if mode_changed {
        apply_window_theme(&app, mode);
    }
    Ok(())
}

fn apply_window_theme(app: &tauri::AppHandle, mode: ThemeMode) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(match mode {
            ThemeMode::Dark => Some(tauri::Theme::Dark),
            ThemeMode::Light => Some(tauri::Theme::Light),
            ThemeMode::System => None,
        });
    }
}

#[tauri::command]
fn load_background(state: State<'_, Workspace>) -> Result<Option<String>> {
    state.store()?.call(Operation::LoadBackground)
}

#[tauri::command]
fn save_interpreter(
    state: State<'_, Workspace>,
    language: String,
    executable: String,
) -> Result<()> {
    state.store()?.call(Operation::SaveInterpreter(language, executable))
}

#[tauri::command]
fn get_interpreter(state: State<'_, Workspace>, language: String) -> Result<Option<String>> {
    state.store()?.call(Operation::GetInterpreter(language))
}

#[tauri::command]
fn list_rules(state: State<'_, Workspace>) -> Result<Vec<Rule>> {
    state.store()?.call(Operation::ListRules)
}

#[tauri::command]
fn rule_references(state: State<'_, Workspace>, id: String) -> Result<Vec<String>> {
    state.store()?.call(Operation::RuleReferences(id))
}

#[tauri::command]
fn delete_rule(state: State<'_, Workspace>, id: String) -> Result<()> {
    state.store()?.call(Operation::DeleteRule(id))
}

#[tauri::command]
fn save_rule(state: State<'_, Workspace>, rule: Rule) -> Result<()> {
    state.store()?.call(Operation::SaveRule(rule))
}

#[tauri::command]
fn trust_rule(state: State<'_, Workspace>, id: String, trusted: bool) -> Result<()> {
    state.store()?.call(Operation::TrustRule(id, trusted))
}

#[tauri::command]
fn rule_trusted(state: State<'_, Workspace>, id: String) -> Result<bool> {
    state.store()?.call(Operation::RuleTrusted(id))
}

#[tauri::command]
async fn test_rule(state: State<'_, Workspace>, id: String, input: Value) -> Result<Value> {
    let store = state.shared_store()?;
    let (rule, runner): (Rule, Option<String>) =
        background(move || store.call(Operation::RuleForTest(id))).await?;
    if rule.kind == RuleKind::Params
        && matches!(input["bodyKind"].as_str(), Some("form" | "multipart"))
        && !input["body"].is_object()
    {
        return Err("表单样例的 Body 必须是字段字典".into());
    }
    let output = rules::run(&rule, input.clone(), runner, rules::Diagnostics::Sample).await?;
    http::validate_rule_output(&rule, &input, &output)?;
    Ok(output)
}

#[tauri::command]
fn preview_request(state: State<'_, Workspace>, request: Request) -> Result<http::Preview> {
    let project: Option<Project> = state.store()?.call(Operation::ProjectForRequest(request.project_id.clone()))?;
    http::preview(project.as_ref(), &request)
}

#[tauri::command]
async fn send_request(
    state: State<'_, Workspace>,
    request: Request,
    operation: String,
    confirmed_environment: Option<String>,
) -> Result<http::Response> {
    let store = state.shared_store()?;
    let request_for_storage = request.clone();
    let (project, rules) = background(move || store.call(Operation::PrepareRequest(request_for_storage))).await?;
    let (cancel, cancelled) = oneshot::channel();
    {
        let mut pending = state.pending.lock().map_err(|_| "请求队列不可用")?;
        if pending.contains_key(&operation) {
            return Err("请求已在执行".into());
        }
        pending.insert(operation.clone(), cancel);
    }
    let request_id = request.id.clone();
    let response = tokio::select! {
        result = http::send(&state.clients, project, request, rules, confirmed_environment) => result,
        _ = cancelled => Err("请求已取消".into()),
    };
    state
        .pending
        .lock()
        .map_err(|_| "请求队列不可用")?
        .remove(&operation);
    if let Ok(response) = &response {
        let store = state.shared_store()?;
        let operation = Operation::RecordResponse(request_id, response.status, response.elapsed);
        let _ = background(move || store.call::<()>(operation)).await;
    }
    response
}

#[tauri::command]
fn cancel_request(state: State<'_, Workspace>, operation: String) -> Result<()> {
    if let Some(sender) = state
        .pending
        .lock()
        .map_err(|_| "请求队列不可用")?
        .remove(&operation)
    {
        let _ = sender.send(());
    }
    Ok(())
}

#[tauri::command]
fn request_history(state: State<'_, Workspace>, id: String) -> Result<Vec<storage_api::HistoryEntry>> {
    state.store()?.call(Operation::RequestHistory(id))
}

async fn background<T: Send + 'static>(
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(job)
        .await
        .map_err(|_| "后台操作失败")?
}

#[tauri::command]
async fn export_backup(
    state: State<'_, Workspace>,
    path: PathBuf,
    project_id: Option<String>,
    password: String,
    secrets: bool,
) -> Result<()> {
    let store = state.shared_store()?;
    background(move || store.call(Operation::ExportBackup(path, project_id, password, secrets))).await
}

#[tauri::command]
async fn preview_backup(path: PathBuf, password: String) -> Result<backup::Preview> {
    background(move || backup::preview(&path, password)).await
}

#[tauri::command]
async fn import_backup(
    state: State<'_, Workspace>,
    path: PathBuf,
    password: String,
) -> Result<usize> {
    let store = state.shared_store()?;
    background(move || store.call(Operation::ImportBackup(path, password))).await
}

#[cfg(target_os = "macos")]
fn native_menu(app: &mut tauri::App) -> tauri::Result<()> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let settings = MenuItemBuilder::with_id("settings", "设置…")
        .accelerator("Cmd+,")
        .build(app)?;
    let project = MenuItemBuilder::with_id("new-project", "新建项目…")
        .accelerator("Cmd+Shift+N")
        .build(app)?;
    let request = MenuItemBuilder::with_id("new-request", "新建接口…")
        .accelerator("Cmd+N")
        .build(app)?;
    let application = SubmenuBuilder::new(app, "x-api")
        .about(None)
        .separator()
        .item(&settings)
        .text("updates", "检查更新…")
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let file = SubmenuBuilder::new(app, "文件")
        .items(&[&project, &request])
        .separator()
        .close_window()
        .build()?;
    let edit = SubmenuBuilder::new(app, "编辑")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "窗口")
        .minimize_with_text("最小化")
        .maximize_with_text("缩放")
        .fullscreen_with_text("切换全屏")
        .build()?;
    app.set_menu(
        MenuBuilder::new(app)
            .items(&[&application, &file, &edit, &window])
            .build()?,
    )?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            native_menu(app)?;
            app.manage(Workspace::default());
            app.manage(updater::InstallLock::default());
            Ok(())
        })
        .on_menu_event(|app, event| {
            let _ = app.emit("native-menu", event.id().as_ref());
        })
        .invoke_handler(tauri::generate_handler![
            initial,
            list_requests,
            load_request,
            save_project,
            save_request,
            delete_project,
            delete_request,
            save_preferences,
            load_background,
            save_interpreter,
            get_interpreter,
            list_rules,
            save_rule,
            rule_references,
            delete_rule,
            trust_rule,
            rule_trusted,
            test_rule,
            preview_request,
            send_request,
            cancel_request,
            request_history,
            export_backup,
            preview_backup,
            import_backup,
            updater::check_update,
            updater::install_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to run x-api");
}

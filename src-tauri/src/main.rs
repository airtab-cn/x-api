mod backup;
mod http;
mod model;
mod rules;
mod store;
mod updater;

use model::*;
use rusqlite::{params, OptionalExtension};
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
    store: OnceLock<Arc<store::Store>>,
    opening: tokio::sync::Mutex<()>,
    clients: http::Clients,
    pending: Pending,
}
impl Workspace {
    fn store(&self) -> Result<&store::Store> {
        self.store
            .get()
            .map(Arc::as_ref)
            .ok_or_else(|| "本地存储尚未打开".into())
    }
    fn shared_store(&self) -> Result<Arc<store::Store>> {
        self.store
            .get()
            .cloned()
            .ok_or_else(|| "本地存储尚未打开".into())
    }
    async fn open_store(&self, app: &tauri::AppHandle, allow_keychain_prompt: bool) -> Result<()> {
        if self.store.get().is_some() {
            return Ok(());
        }
        let _opening = self
            .opening
            .try_lock()
            .map_err(|_| "正在打开存储，请先完成已有的系统授权")?;
        if self.store.get().is_some() {
            return Ok(());
        }
        let directory = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "无法定位本地数据目录")?;
        let store = background(move || {
            std::fs::create_dir_all(&directory).map_err(|_| "无法创建本地数据目录")?;
            store::Store::open(&directory.join("workspace.db"), allow_keychain_prompt)
        })
        .await?;
        self.store
            .set(Arc::new(store))
            .map_err(|_| "本地存储已经打开".into())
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
    state
        .open_store(&app, allow_keychain_prompt.unwrap_or(false))
        .await?;
    let connection = state.store()?.conn()?;
    let initial = Initial {
        projects: store::table(&connection, "SELECT data FROM projects ORDER BY rowid")?,
        has_root_requests: store::has_root_requests(&connection)?,
        preferences: store::preferences(&connection)?,
        version: app.package_info().version.to_string(),
        repository: option_env!("XAPI_REPOSITORY")
            .filter(|url| url.starts_with("https://github.com/"))
            .or(Some("https://github.com/airtab-cn/x-api")),
    };
    drop(connection);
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
    store::request_rows(
        &*state.store()?.conn()?,
        project_id.as_deref(),
        &query,
        offset,
        tag_id.as_deref(),
    )
}

#[tauri::command]
fn load_request(state: State<'_, Workspace>, id: String) -> Result<Request> {
    store::request(&*state.store()?.conn()?, &id)
}

#[tauri::command]
fn save_project(state: State<'_, Workspace>, project: Project) -> Result<()> {
    let connection = state.store()?.conn()?;
    store::require_rules(&connection, &project.transforms)?;
    store::save_project(&connection, &project)
}

#[tauri::command]
fn save_request(state: State<'_, Workspace>, request: Request) -> Result<()> {
    let connection = state.store()?.conn()?;
    store::require_rules(&connection, &request.transforms)?;
    store::save_request(&connection, &request)
}

#[tauri::command]
fn delete_project(state: State<'_, Workspace>, id: String) -> Result<()> {
    state
        .store()?
        .conn()?
        .execute("DELETE FROM projects WHERE id=?1", [id])
        .map_err(store::db_error)?;
    Ok(())
}

#[tauri::command]
fn delete_request(state: State<'_, Workspace>, id: String) -> Result<()> {
    state
        .store()?
        .conn()?
        .execute("DELETE FROM requests WHERE id=?1", [id])
        .map_err(store::db_error)?;
    Ok(())
}

#[tauri::command]
fn save_preferences(
    app: tauri::AppHandle,
    state: State<'_, Workspace>,
    preferences: Preferences,
    background: Option<String>,
) -> Result<()> {
    let mut connection = state.store()?.conn()?;
    let mode_changed =
        store::preferences(&connection)?.appearance.theme != preferences.appearance.theme;
    let transaction = connection.transaction().map_err(store::db_error)?;
    store::save_preferences(&transaction, &preferences)?;
    if let Some(image) = background {
        store::save_background(&transaction, &image)?;
    }
    transaction.commit().map_err(store::db_error)?;
    drop(connection);
    if mode_changed {
        apply_window_theme(&app, preferences.appearance.theme);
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
    store::background(&*state.store()?.conn()?)
}

#[tauri::command]
fn save_interpreter(
    state: State<'_, Workspace>,
    language: String,
    executable: String,
) -> Result<()> {
    if !matches!(language.as_str(), "python" | "bash") {
        return Err("无效的解释器语言".into());
    }
    if !executable.is_empty()
        && (!PathBuf::from(&executable).is_absolute() || !PathBuf::from(&executable).is_file())
    {
        return Err("请选择存在的本机解释器文件".into());
    }
    state.store()?.conn()?.execute(
        "INSERT INTO settings VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET data=excluded.data",
        params![format!("interpreter:{language}"), executable],
    ).map_err(store::db_error)?;
    Ok(())
}

fn interpreter(connection: &rusqlite::Connection, language: &str) -> Result<Option<String>> {
    let value: Option<String> = connection
        .query_row(
            "SELECT data FROM settings WHERE name=?1",
            [format!("interpreter:{language}")],
            |row| row.get(0),
        )
        .optional()
        .map_err(store::db_error)?;
    Ok(value.filter(|value| !value.is_empty()))
}

#[tauri::command]
fn get_interpreter(state: State<'_, Workspace>, language: String) -> Result<Option<String>> {
    interpreter(&*state.store()?.conn()?, &language)
}

#[tauri::command]
fn list_rules(state: State<'_, Workspace>) -> Result<Vec<Rule>> {
    store::rules(&*state.store()?.conn()?)
}

#[tauri::command]
fn rule_references(state: State<'_, Workspace>, id: String) -> Result<Vec<String>> {
    store::rule_references(&*state.store()?.conn()?, &id)
}

#[tauri::command]
fn delete_rule(state: State<'_, Workspace>, id: String) -> Result<()> {
    let mut connection = state.store()?.conn()?;
    store::delete_rule(&mut connection, &id)
}

#[tauri::command]
fn save_rule(state: State<'_, Workspace>, rule: Rule) -> Result<()> {
    let mut connection = state.store()?.conn()?;
    let transaction = connection.transaction().map_err(store::db_error)?;
    store::save_rule(&transaction, &rule)?;
    transaction
        .execute(
            "DELETE FROM trusted WHERE rule_id=?1 AND digest<>?2",
            params![rule.id, rules::digest(&rule)],
        )
        .map_err(store::db_error)?;
    transaction.commit().map_err(store::db_error)?;
    Ok(())
}

#[tauri::command]
fn trust_rule(state: State<'_, Workspace>, id: String, trusted: bool) -> Result<()> {
    let connection = state.store()?.conn()?;
    if trusted {
        let rule = store::rule(&connection, &id)?;
        connection.execute("INSERT INTO trusted VALUES (?1,?2) ON CONFLICT(rule_id) DO UPDATE SET digest=excluded.digest",
            params![rule.id, rules::digest(&rule)]).map_err(store::db_error)?;
    } else {
        connection
            .execute("DELETE FROM trusted WHERE rule_id=?1", [id])
            .map_err(store::db_error)?;
    }
    Ok(())
}

fn ensure_trusted(connection: &rusqlite::Connection, rule: &Rule) -> Result<()> {
    let trusted: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM trusted WHERE rule_id=?1 AND digest=?2)",
            params![rule.id, rules::digest(rule)],
            |row| row.get(0),
        )
        .map_err(store::db_error)?;
    if !trusted {
        return Err("此版本的规则未获本机信任，请到规则库审查并信任".into());
    }
    Ok(())
}

#[tauri::command]
fn rule_trusted(state: State<'_, Workspace>, id: String) -> Result<bool> {
    let connection = state.store()?.conn()?;
    let rule = store::rule(&connection, &id)?;
    Ok(ensure_trusted(&connection, &rule).is_ok())
}

#[tauri::command]
async fn test_rule(state: State<'_, Workspace>, id: String, input: Value) -> Result<Value> {
    let (rule, runner) = {
        let connection = state.store()?.conn()?;
        let rule = store::rule(&connection, &id)?;
        ensure_trusted(&connection, &rule)?;
        let runner = interpreter(&connection, &rule.language)?;
        (rule, runner)
    };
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
    let connection = state.store()?.conn()?;
    http::preview(
        store::project(&connection, request.project_id.as_deref())?.as_ref(),
        &request,
    )
}

#[tauri::command]
async fn send_request(
    state: State<'_, Workspace>,
    request: Request,
    operation: String,
    confirmed_environment: Option<String>,
) -> Result<http::Response> {
    let (project, rules) = {
        let connection = state.store()?.conn()?;
        let project = store::project(&connection, request.project_id.as_deref())?;
        request.validate(project.as_ref())?;
        let load = |id: Option<&str>, kind| -> Result<_> {
            id.map(|id| {
                let rule = store::rule(&connection, id)?;
                if rule.kind != kind {
                    return Err("所选前置规则与处理模块不匹配".into());
                }
                ensure_trusted(&connection, &rule)?;
                let runner = interpreter(&connection, &rule.language)?;
                Ok((rule, runner))
            })
            .transpose()
        };
        let transforms = if request.inherit_rule {
            project.as_ref().map(|project| &project.transforms)
        } else {
            Some(&request.transforms)
        };
        let rules = http::PreRequest {
            params: load(
                transforms.and_then(|rules| rules.params.as_deref()),
                RuleKind::Params,
            )?,
            header: load(
                transforms.and_then(|rules| rules.header.as_deref()),
                RuleKind::Header,
            )?,
        };
        (project, rules)
    };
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
        if let Ok(connection) = state.store()?.conn() {
            let _ = connection.execute(
                "INSERT INTO history (request_id,status,elapsed) VALUES (?1,?2,?3)",
                params![request_id, response.status, response.elapsed],
            );
            let _ = connection.execute("DELETE FROM history WHERE id IN (SELECT id FROM history ORDER BY id DESC LIMIT -1 OFFSET 500)", []);
        }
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

#[derive(Serialize)]
struct HistoryEntry {
    at: u64,
    status: u16,
    elapsed: u64,
}

#[tauri::command]
fn request_history(state: State<'_, Workspace>, id: String) -> Result<Vec<HistoryEntry>> {
    let connection = state.store()?.conn()?;
    let mut statement = connection
        .prepare(
            "SELECT at,status,elapsed FROM history WHERE request_id=?1 ORDER BY id DESC LIMIT 40",
        )
        .map_err(store::db_error)?;
    let entries = statement
        .query_map([id], |row| {
            Ok(HistoryEntry {
                at: row.get(0)?,
                status: row.get(1)?,
                elapsed: row.get(2)?,
            })
        })
        .map_err(store::db_error)?;
    entries
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(store::db_error)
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
    background(move || {
        backup::export(
            &*store.conn()?,
            &path,
            project_id.as_deref(),
            password,
            secrets,
        )
    })
    .await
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
    background(move || backup::import(&store, &path, password)).await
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

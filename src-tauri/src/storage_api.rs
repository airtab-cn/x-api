use crate::{backup, http, model::*, rules, store};
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(target_os = "macos")]
#[derive(Serialize, Deserialize)]
pub enum Message {
    Ping,
    Open { prompt: bool },
    Run(Box<Operation>),
}

#[derive(Serialize, Deserialize)]
pub enum Operation {
    Initial,
    ListRequests(Option<String>, String, u32, Option<String>),
    LoadRequest(String),
    SaveProject(Project),
    SaveRequest(Request),
    DeleteProject(String),
    DeleteRequest(String),
    SavePreferences(Preferences, Option<String>),
    LoadBackground,
    SaveInterpreter(String, String),
    GetInterpreter(String),
    ListRules,
    RuleReferences(String),
    DeleteRule(String),
    SaveRule(Rule),
    TrustRule(String, bool),
    RuleTrusted(String),
    RuleForTest(String),
    ProjectForRequest(Option<String>),
    PrepareRequest(Request),
    RecordResponse(String, u16, u64),
    RequestHistory(String),
    ExportBackup(PathBuf, Option<String>, String, bool),
    ImportBackup(PathBuf, String),
}

#[derive(Serialize, Deserialize)]
pub struct Initial {
    pub projects: Vec<Project>,
    pub has_root_requests: bool,
    pub preferences: Preferences,
}

#[derive(Serialize, Deserialize)]
pub struct HistoryEntry {
    at: u64,
    status: u16,
    elapsed: u64,
}

pub fn decode<T: DeserializeOwned>(response: &[u8]) -> Result<T> {
    serde_json::from_slice::<Result<T>>(response)
        .map_err(|_| "本地存储返回了无效数据")?
}

pub fn execute(store: &store::Store, operation: Operation) -> Vec<u8> {
    let result = execute_operation(store, operation);
    serde_json::to_vec(&result).expect("storage response is serializable")
}

fn value<T: Serialize>(output: T) -> Result<serde_json::Value> {
    serde_json::to_value(output).map_err(|_| "本地存储无法编码响应".into())
}

fn execute_operation(store: &store::Store, operation: Operation) -> Result<serde_json::Value> {
    match operation {
        Operation::Initial => {
            let connection = store.conn()?;
            value(Initial {
                projects: store::table(&connection, "SELECT data FROM projects ORDER BY rowid")?,
                has_root_requests: store::has_root_requests(&connection)?,
                preferences: store::preferences(&connection)?,
            })
        }
        Operation::ListRequests(project, query, offset, tag) => value(store::request_rows(
            &*store.conn()?, project.as_deref(), &query, offset, tag.as_deref(),
        )?),
        Operation::LoadRequest(id) => value(store::request(&*store.conn()?, &id)?),
        Operation::SaveProject(project) => {
            let connection = store.conn()?;
            store::require_rules(&connection, &project.transforms)?;
            store::save_project(&connection, &project)?;
            value(())
        }
        Operation::SaveRequest(request) => {
            let connection = store.conn()?;
            store::require_rules(&connection, &request.transforms)?;
            store::save_request(&connection, &request)?;
            value(())
        }
        Operation::DeleteProject(id) => {
            store.conn()?.execute("DELETE FROM projects WHERE id=?1", [id]).map_err(store::db_error)?;
            value(())
        }
        Operation::DeleteRequest(id) => {
            store.conn()?.execute("DELETE FROM requests WHERE id=?1", [id]).map_err(store::db_error)?;
            value(())
        }
        Operation::SavePreferences(preferences, background) => {
            let mut connection = store.conn()?;
            let mode_changed = store::preferences(&connection)?.appearance.theme != preferences.appearance.theme;
            let transaction = connection.transaction().map_err(store::db_error)?;
            store::save_preferences(&transaction, &preferences)?;
            if let Some(image) = background {
                store::save_background(&transaction, &image)?;
            }
            transaction.commit().map_err(store::db_error)?;
            value(mode_changed)
        }
        Operation::LoadBackground => value(store::background(&*store.conn()?)?),
        Operation::SaveInterpreter(language, executable) => {
            if !matches!(language.as_str(), "python" | "bash") {
                return Err("无效的解释器语言".into());
            }
            if !executable.is_empty()
                && (!PathBuf::from(&executable).is_absolute() || !PathBuf::from(&executable).is_file())
            {
                return Err("请选择存在的本机解释器文件".into());
            }
            store.conn()?.execute(
                "INSERT INTO settings VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET data=excluded.data",
                params![format!("interpreter:{language}"), executable],
            ).map_err(store::db_error)?;
            value(())
        }
        Operation::GetInterpreter(language) => value(interpreter(&*store.conn()?, &language)?),
        Operation::ListRules => value(store::rules(&*store.conn()?)?),
        Operation::RuleReferences(id) => value(store::rule_references(&*store.conn()?, &id)?),
        Operation::DeleteRule(id) => {
            let mut connection = store.conn()?;
            store::delete_rule(&mut connection, &id)?;
            value(())
        }
        Operation::SaveRule(rule) => {
            let mut connection = store.conn()?;
            let transaction = connection.transaction().map_err(store::db_error)?;
            store::save_rule(&transaction, &rule)?;
            transaction.execute(
                "DELETE FROM trusted WHERE rule_id=?1 AND digest<>?2",
                params![rule.id, rules::digest(&rule)],
            ).map_err(store::db_error)?;
            transaction.commit().map_err(store::db_error)?;
            value(())
        }
        Operation::TrustRule(id, trusted) => {
            let connection = store.conn()?;
            if trusted {
                let rule = store::rule(&connection, &id)?;
                connection.execute(
                    "INSERT INTO trusted VALUES (?1,?2) ON CONFLICT(rule_id) DO UPDATE SET digest=excluded.digest",
                    params![rule.id, rules::digest(&rule)],
                ).map_err(store::db_error)?;
            } else {
                connection.execute("DELETE FROM trusted WHERE rule_id=?1", [id]).map_err(store::db_error)?;
            }
            value(())
        }
        Operation::RuleTrusted(id) => {
            let connection = store.conn()?;
            let rule = store::rule(&connection, &id)?;
            value(ensure_trusted(&connection, &rule).is_ok())
        }
        Operation::RuleForTest(id) => {
            let connection = store.conn()?;
            let rule = store::rule(&connection, &id)?;
            ensure_trusted(&connection, &rule)?;
            let runner = interpreter(&connection, &rule.language)?;
            value((rule, runner))
        }
        Operation::ProjectForRequest(project_id) => {
            value(store::project(&*store.conn()?, project_id.as_deref())?)
        }
        Operation::PrepareRequest(request) => {
            let connection = store.conn()?;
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
                }).transpose()
            };
            let transforms = if request.inherit_rule {
                project.as_ref().map(|project| &project.transforms)
            } else {
                Some(&request.transforms)
            };
            let rules = http::PreRequest {
                params: load(transforms.and_then(|rules| rules.params.as_deref()), RuleKind::Params)?,
                header: load(transforms.and_then(|rules| rules.header.as_deref()), RuleKind::Header)?,
            };
            value((project, rules))
        }
        Operation::RecordResponse(id, status, elapsed) => {
            let connection = store.conn()?;
            let _ = connection.execute(
                "INSERT INTO history (request_id,status,elapsed) VALUES (?1,?2,?3)",
                params![id, status, elapsed],
            );
            let _ = connection.execute("DELETE FROM history WHERE id IN (SELECT id FROM history ORDER BY id DESC LIMIT -1 OFFSET 500)", []);
            value(())
        }
        Operation::RequestHistory(id) => {
            let connection = store.conn()?;
            let mut statement = connection.prepare(
                "SELECT at,status,elapsed FROM history WHERE request_id=?1 ORDER BY id DESC LIMIT 40",
            ).map_err(store::db_error)?;
            let entries = statement.query_map([id], |row| {
                Ok(HistoryEntry { at: row.get(0)?, status: row.get(1)?, elapsed: row.get(2)? })
            }).map_err(store::db_error)?;
            value(entries.collect::<rusqlite::Result<Vec<_>>>().map_err(store::db_error)?)
        }
        Operation::ExportBackup(path, project_id, password, secrets) => {
            backup::export(&*store.conn()?, &path, project_id.as_deref(), password, secrets)?;
            value(())
        }
        Operation::ImportBackup(path, password) => value(backup::import(store, &path, password)?),
    }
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

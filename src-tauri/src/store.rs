use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};
use zeroize::Zeroizing;

pub struct Store(Mutex<Connection>);
#[cfg(target_os = "macos")]
pub const UNLOCK_REQUIRED: &str = "XAPI_STORAGE_AUTH_REQUIRED";

pub fn db_error(error: rusqlite::Error) -> String {
    format!("本地数据库操作失败：{error}")
}

pub fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|_| "无法序列化数据".into())
}

pub fn decode<T: DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(|_| "数据格式无效".into())
}

impl Store {
    pub fn open(path: &Path, _allow_keychain_prompt: bool) -> Result<Self> {
        let key = load_key(path, _allow_keychain_prompt)?;
        Ok(Self(Mutex::new(open_cipher(path, &key)?)))
    }

    pub fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| "数据库暂不可用".into())
    }
}

fn load_key(path: &Path, _allow_keychain_prompt: bool) -> Result<Zeroizing<String>> {
    #[cfg(target_os = "macos")]
    let _interaction_lock = {
        use security_framework::os::macos::keychain::SecKeychain;
        if !_allow_keychain_prompt
            && SecKeychain::user_interaction_allowed().map_err(|_| "无法检查钥匙串授权状态")?
        {
            Some(SecKeychain::disable_user_interaction().map_err(|_| "无法静默读取钥匙串")?)
        } else {
            None
        }
    };
    #[cfg(target_os = "macos")]
    if option_env!("XAPI_STORAGE_TEST_NAMESPACE").is_some() {
        use security_framework::os::macos::{keychain::SecKeychain, passwords::find_generic_password};
        let keychain = SecKeychain::open(path.with_file_name("test.keychain-db"))
            .map_err(|_| "无法打开测试钥匙串")?;
        let (key, _) = find_generic_password(Some(&[keychain]), "app.xapi.desktop", "database-v1")
            .map_err(|error| credential_error(keyring::Error::PlatformFailure(Box::new(error)), "无法打开测试凭据"))?;
        return std::str::from_utf8(&key)
            .map(|value| Zeroizing::new(value.to_owned())).map_err(|_| "测试凭据格式无效".into());
    }
    load_existing_or_create(path)
}

fn credential_error(error: keyring::Error, fallback: &str) -> String {
    #[cfg(target_os = "macos")]
    if let keyring::Error::PlatformFailure(source) = &error {
        if source
            .downcast_ref::<security_framework::base::Error>()
            .is_some_and(|error| matches!(error.code(), -128 | -25293 | -25308 | -25315))
        {
            return UNLOCK_REQUIRED.into();
        }
    }
    let _ = error;
    fallback.into()
}

fn load_existing_or_create(path: &Path) -> Result<Zeroizing<String>> {
    let key_entry =
        keyring::Entry::new("app.xapi.desktop", "database-v1").map_err(|_| "无法访问系统凭据库")?;
    match key_entry.get_password() {
        Ok(key) => Ok(Zeroizing::new(key)),
        Err(keyring::Error::NoEntry) if !path.exists() => {
            let key = Zeroizing::new(format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ));
            key_entry
                .set_password(&key)
                .map_err(|error| credential_error(error, "无法在系统凭据库保存数据库密钥"))?;
            Ok(key)
        }
        Err(keyring::Error::NoEntry) => {
            Err("现有数据库的密钥不在系统凭据库中。数据库未被修改。".into())
        }
        Err(error) => Err(credential_error(
            error,
            "系统凭据库不可用，无法读取数据库密钥",
        )),
    }
}

fn open_cipher(path: &Path, key: &str) -> Result<Connection> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("数据库密钥格式无效".into());
    }
    let mut connection = Connection::open(path).map_err(db_error)?;
    let cipher: String = connection
        .query_row("PRAGMA cipher_version", [], |row| row.get(0))
        .map_err(|_| "SQLCipher 未启用，拒绝打开数据库")?;
    if cipher.is_empty() {
        return Err("SQLCipher 未启用".into());
    }
    let pragma = Zeroizing::new(format!("PRAGMA key=\"x'{key}'\";"));
    connection.execute_batch(&pragma).map_err(db_error)?;
    connection.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA secure_delete=ON;
         CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS requests (
           id TEXT PRIMARY KEY, project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
           tag_id TEXT, name TEXT NOT NULL, method TEXT NOT NULL, path TEXT NOT NULL, data TEXT NOT NULL,
           CHECK ((project_id IS NULL) = (tag_id IS NULL))
         );
         CREATE INDEX IF NOT EXISTS requests_name ON requests(project_id, name COLLATE NOCASE, id);
         CREATE INDEX IF NOT EXISTS requests_tag ON requests(project_id, tag_id, name COLLATE NOCASE, id);
         CREATE TABLE IF NOT EXISTS rules (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS trusted (rule_id TEXT PRIMARY KEY, digest TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS history (
           id INTEGER PRIMARY KEY, request_id TEXT NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
           at INTEGER NOT NULL DEFAULT (unixepoch()), status INTEGER NOT NULL, elapsed INTEGER NOT NULL
         );"
    ).map_err(db_error)?;
    let requires_migration: bool = connection
        .query_row(
            "SELECT [notnull] FROM pragma_table_info('requests') WHERE name='project_id'",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if requires_migration {
        connection
            .pragma_update(None, "foreign_keys", false)
            .map_err(db_error)?;
        let transaction = connection.transaction().map_err(db_error)?;
        transaction.execute_batch(
            "CREATE TABLE requests_new (
               id TEXT PRIMARY KEY, project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
               tag_id TEXT, name TEXT NOT NULL, method TEXT NOT NULL, path TEXT NOT NULL, data TEXT NOT NULL,
               CHECK ((project_id IS NULL) = (tag_id IS NULL))
             );
             INSERT INTO requests_new (id, project_id, tag_id, name, method, path, data)
                SELECT id, project_id, tag_id, name, method, path, data FROM requests;
             DROP TABLE requests;
             ALTER TABLE requests_new RENAME TO requests;
             CREATE INDEX requests_name ON requests(project_id, name COLLATE NOCASE, id);
             CREATE INDEX requests_tag ON requests(project_id, tag_id, name COLLATE NOCASE, id);",
        ).map_err(db_error)?;
        let invalid: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
                [],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        if invalid {
            return Err("接口迁移未通过关联校验，本地数据未修改".into());
        }
        transaction.commit().map_err(db_error)?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(db_error)?;
    }
    Ok(connection)
}

pub fn table<T: DeserializeOwned>(connection: &Connection, sql: &str) -> Result<Vec<T>> {
    let mut statement = connection.prepare(sql).map_err(db_error)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(db_error)?;
    rows.map(|row| decode(&row.map_err(db_error)?)).collect()
}

fn record<T: DeserializeOwned>(connection: &Connection, sql: &str, id: &str) -> Result<T> {
    let json: Option<String> = connection
        .query_row(sql, [id], |row| row.get(0))
        .optional()
        .map_err(db_error)?;
    decode(&json.ok_or("该记录不存在")?)
}

pub fn project(connection: &Connection, id: Option<&str>) -> Result<Option<Project>> {
    id.map(|id| record(connection, "SELECT data FROM projects WHERE id=?1", id))
        .transpose()
}

pub fn request(connection: &Connection, id: &str) -> Result<Request> {
    record(connection, "SELECT data FROM requests WHERE id=?1", id)
}

pub fn rule(connection: &Connection, id: &str) -> Result<Rule> {
    record(connection, "SELECT data FROM rules WHERE id=?1", id)
}

pub fn rules(connection: &Connection) -> Result<Vec<Rule>> {
    table(connection, "SELECT data FROM rules WHERE json_extract(data, '$.kind') IN ('header', 'params') ORDER BY rowid")
}

pub fn rule_references(connection: &Connection, id: &str) -> Result<Vec<String>> {
    let mut statement = connection.prepare(
        "SELECT '项目「' || json_extract(data, '$.name') || '」的默认规则' FROM projects
         WHERE ?1 IN (json_extract(data, '$.transforms.header'), json_extract(data, '$.transforms.params'))
         UNION ALL
         SELECT COALESCE('项目「' || json_extract(p.data, '$.name') || '」 / ', '') || '接口「' || r.name || '」'
         FROM requests r LEFT JOIN projects p ON p.id=r.project_id
         WHERE ?1 IN (json_extract(r.data, '$.transforms.header'), json_extract(r.data, '$.transforms.params'))
         LIMIT 6"
    ).map_err(db_error)?;
    let rows = statement
        .query_map([id], |row| row.get::<_, String>(0))
        .map_err(db_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db_error)
}

fn rule_in_use(references: &[String]) -> String {
    let names = references
        .iter()
        .take(5)
        .cloned()
        .collect::<Vec<_>>()
        .join("、");
    let suffix = if references.len() > 5 { "等" } else { "" };
    format!("规则正在被 {names}{suffix} 使用，请先解除引用再删除。")
}

pub fn delete_rule(connection: &mut Connection, id: &str) -> Result<()> {
    let transaction = connection.transaction().map_err(db_error)?;
    let references = rule_references(&transaction, id)?;
    if !references.is_empty() {
        return Err(rule_in_use(&references));
    }
    transaction
        .execute("DELETE FROM trusted WHERE rule_id=?1", [id])
        .map_err(db_error)?;
    transaction
        .execute("DELETE FROM rules WHERE id=?1", [id])
        .map_err(db_error)?;
    transaction.commit().map_err(db_error)
}

pub fn require_rules(connection: &Connection, transforms: &TransformRules) -> Result<()> {
    for id in transforms.ids() {
        rule(connection, id).map_err(|_| "所选规则已不存在，请在前置处理里重新选择")?;
    }
    Ok(())
}

pub fn save_project(connection: &Connection, project: &Project) -> Result<()> {
    project.validate()?;
    let mut statement = connection
        .prepare("SELECT DISTINCT tag_id FROM requests WHERE project_id=?1")
        .map_err(db_error)?;
    let ids = statement
        .query_map([&project.id], |row| row.get::<_, String>(0))
        .map_err(db_error)?;
    for id in ids {
        let id = id.map_err(db_error)?;
        if !project.tags.iter().any(|tag| tag.id == id) {
            return Err("请先迁移使用该标签的接口，再删除标签".into());
        }
    }
    connection
        .execute(
            "INSERT INTO projects VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![project.id, encode(project)?],
        )
        .map_err(db_error)?;
    Ok(())
}

pub fn save_request(connection: &Connection, request: &Request) -> Result<()> {
    request.validate(project(connection, request.project_id.as_deref())?.as_ref())?;
    connection
        .execute(
            "INSERT INTO requests VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET
         project_id=excluded.project_id, tag_id=excluded.tag_id, name=excluded.name,
         method=excluded.method, path=excluded.path, data=excluded.data",
            params![
                request.id,
                request.project_id,
                request.tag_id,
                request.name,
                request.method,
                request.path,
                encode(request)?
            ],
        )
        .map_err(db_error)?;
    Ok(())
}

pub fn save_rule(connection: &Connection, rule: &Rule) -> Result<()> {
    rule.validate()?;
    connection
        .execute(
            "INSERT INTO rules VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![rule.id, encode(rule)?],
        )
        .map_err(db_error)?;
    Ok(())
}

pub fn request_rows(
    connection: &Connection,
    project_id: Option<&str>,
    query: &str,
    offset: u32,
    tag_id: Option<&str>,
) -> Result<Vec<RequestRow>> {
    let project = project(connection, project_id)?;
    let order = if project
        .as_ref()
        .is_some_and(|project| project.sort == "tag")
    {
        "COALESCE((SELECT json_extract(tag.value, '$.name') FROM json_each(?4, '$.tags') tag WHERE json_extract(tag.value, '$.id')=requests.tag_id),'') COLLATE NOCASE, name COLLATE NOCASE, id"
    } else {
        "name COLLATE NOCASE, id"
    };
    let sql = format!(
        "SELECT id,project_id,tag_id,name,method,path FROM requests
         WHERE project_id IS ?1 AND (?5 IS NULL OR tag_id=?5)
         AND (?2='' OR instr(lower(name),lower(?2))>0 OR instr(lower(method || ' ' || path),lower(?2))>0)
         ORDER BY {order} LIMIT 150 OFFSET ?3");
    let mut statement = connection.prepare(&sql).map_err(db_error)?;
    let rows = statement
        .query_map(
            params![project_id, query.trim(), offset, encode(&project)?, tag_id],
            |row| {
                Ok(RequestRow {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    tag_id: row.get(2)?,
                    name: row.get(3)?,
                    method: row.get(4)?,
                    path: row.get(5)?,
                })
            },
        )
        .map_err(db_error)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)
}

pub fn has_root_requests(connection: &Connection) -> Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM requests WHERE project_id IS NULL)",
            [],
            |row| row.get(0),
        )
        .map_err(db_error)
}

pub fn preferences(connection: &Connection) -> Result<Preferences> {
    let value: Option<String> = connection
        .query_row(
            "SELECT data FROM settings WHERE name='preferences'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?;
    let mut preferences: Preferences =
        value.map_or_else(|| Ok(Preferences::default()), |data| decode(&data))?;
    let accent = &mut preferences.appearance.accent;
    if accent.eq_ignore_ascii_case("#1976e9") {
        *accent = "#1e90ff".into();
    } else if accent.eq_ignore_ascii_case("#198a67") {
        *accent = "#72f54a".into();
    }
    Ok(preferences)
}

pub fn save_preferences(connection: &Connection, preferences: &Preferences) -> Result<()> {
    preferences.appearance.validate()?;
    connection.execute("INSERT INTO settings VALUES ('preferences',?1) ON CONFLICT(name) DO UPDATE SET data=excluded.data",
        [encode(preferences)?]).map_err(db_error)?;
    Ok(())
}

pub fn background(connection: &Connection) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT data FROM settings WHERE name='background'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)
}

pub fn save_background(connection: &Connection, image: &str) -> Result<()> {
    if image.is_empty() {
        connection
            .execute("DELETE FROM settings WHERE name='background'", [])
            .map_err(db_error)?;
        return Ok(());
    }
    let valid = image.split_once(",").is_some_and(|(prefix, data)| {
        matches!(
            prefix,
            "data:image/png;base64" | "data:image/jpeg;base64" | "data:image/webp;base64"
        ) && !data.is_empty()
            && data.len() <= (8 * 1024 * 1024usize).div_ceil(3) * 4
            && data
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
    });
    if !valid {
        return Err("背景图片必须是 8 MB 以内的 PNG、JPEG 或 WebP".into());
    }
    connection.execute("INSERT INTO settings VALUES ('background',?1) ON CONFLICT(name) DO UPDATE SET data=excluded.data", [image]).map_err(db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_deletion_requires_removing_project_and_request_references() {
        let directory = tempfile::tempdir().unwrap();
        let mut connection =
            open_cipher(&directory.path().join("rules.db"), &"ab".repeat(32)).unwrap();
        let rule = Rule {
            id: "shared".into(),
            name: "Shared rule".into(),
            kind: RuleKind::Params,
            language: "js".into(),
            code: "function process_request() { return {}; }".into(),
        };
        let (mut project, mut request) = crate::model::fixtures::sample();
        project.transforms.params = Some(rule.id.clone());
        request.transforms.params = Some(rule.id.clone());
        save_rule(&connection, &rule).unwrap();
        connection
            .execute("INSERT INTO trusted VALUES (?1, 'digest')", [&rule.id])
            .unwrap();
        save_project(&connection, &project).unwrap();
        save_request(&connection, &request).unwrap();
        let error = delete_rule(&mut connection, &rule.id).unwrap_err();
        assert!(error.contains(&project.name) && error.contains(&request.name));
        project.transforms.params = None;
        save_project(&connection, &project).unwrap();
        assert!(delete_rule(&mut connection, &rule.id).is_err());
        request.transforms.params = None;
        save_request(&connection, &request).unwrap();
        delete_rule(&mut connection, &rule.id).unwrap();
        assert!(rules(&connection).unwrap().is_empty());
        let trust: i64 = connection
            .query_row("SELECT COUNT(*) FROM trusted", [], |row| row.get(0))
            .unwrap();
        assert_eq!(trust, 0);
    }

    #[test]
    fn older_preferences_default_to_an_expanded_sidebar() {
        let data =
            r#"{"showEnvironment":true,"showMethod":false,"showPlatform":true,"autoCheck":false}"#;
        let restored: Preferences = decode(data).unwrap();
        assert!(!restored.sidebar_collapsed);
        assert!(!restored.auto_save);
        assert!(restored.show_platform);
        assert_eq!(restored.appearance.theme, ThemeMode::Dark);
        assert!(restored.appearance.transparency.is_none());
    }

    #[test]
    fn previous_blue_and_green_presets_use_the_new_palette() {
        let directory = tempfile::tempdir().unwrap();
        let connection =
            open_cipher(&directory.path().join("palette.db"), &"ab".repeat(32)).unwrap();
        let mut settings = Preferences::default();
        for (previous, expected) in [
            ("#1976E9", "#1e90ff"),
            ("#198a67", "#72f54a"),
            ("#45a244", "#45a244"),
        ] {
            settings.appearance.accent = previous.into();
            save_preferences(&connection, &settings).unwrap();
            assert_eq!(
                preferences(&connection).unwrap().appearance.accent,
                expected
            );
        }
    }

    #[test]
    fn appearance_and_background_are_stored_locally_and_validated() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("appearance.db");
        let key = "ab".repeat(32);
        let connection = open_cipher(&path, &key).unwrap();
        let mut options = Preferences::default();
        options.auto_save = true;
        options.appearance = Appearance {
            theme: ThemeMode::Light,
            transparency: Some(72),
            accent: "#1885ff".into(),
        };
        save_preferences(&connection, &options).unwrap();
        let image = "data:image/png;base64,iVBORw0KGgo=";
        save_background(&connection, image).unwrap();
        assert!(save_background(&connection, "data:image/svg+xml;base64,PHN2Zz4=").is_err());
        options.appearance.transparency = Some(101);
        assert!(save_preferences(&connection, &options).is_err());
        drop(connection);

        let connection = open_cipher(&path, &key).unwrap();
        let preferences = preferences(&connection).unwrap();
        assert!(preferences.auto_save);
        let restored = preferences.appearance;
        assert_eq!(restored.theme, ThemeMode::Light);
        assert_eq!(restored.transparency, Some(72));
        assert_eq!(restored.accent, "#1885ff");
        assert_eq!(background(&connection).unwrap().as_deref(), Some(image));
        save_background(&connection, "").unwrap();
        assert!(background(&connection).unwrap().is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_permission_errors_request_unlock_without_changing_the_key() {
        use security_framework::base::Error;
        for status in [-128, -25293, -25308, -25315] {
            let error = keyring::Error::PlatformFailure(Box::new(Error::from_code(status)));
            assert_eq!(credential_error(error, "other error"), UNLOCK_REQUIRED);
        }
        let error = keyring::Error::PlatformFailure(Box::new(Error::from_code(-50)));
        assert_eq!(credential_error(error, "other error"), "other error");
    }

    #[test]
    fn database_is_keyed_and_not_plaintext() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("test.db");
        let key = "ab".repeat(32);
        let fresh = open_cipher(&path, &key).unwrap();
        assert!(table::<Project>(&fresh, "SELECT data FROM projects")
            .unwrap()
            .is_empty());
        assert!(!has_root_requests(&fresh).unwrap());
        drop(fresh);
        assert!(!std::fs::read(&path)
            .unwrap()
            .starts_with(b"SQLite format 3"));
        assert!(open_cipher(&path, &"cd".repeat(32)).is_err());
        assert!(open_cipher(&path, &key).is_ok());
    }

    #[test]
    fn older_database_preserves_project_requests_and_history_after_root_migration() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("test.db");
        let key = "ab".repeat(32);
        let connection = open_cipher(&path, &key).unwrap();
        connection.execute_batch(
            "DROP TABLE requests;
             CREATE TABLE requests (
                id TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                tag_id TEXT NOT NULL, name TEXT NOT NULL, method TEXT NOT NULL, path TEXT NOT NULL, data TEXT NOT NULL
             );",
        ).unwrap();
        let (project, request) = crate::model::fixtures::sample();
        save_project(&connection, &project).unwrap();
        save_request(&connection, &request).unwrap();
        connection
            .execute(
                "INSERT INTO history (request_id, status, elapsed) VALUES (?1, 200, 42)",
                [&request.id],
            )
            .unwrap();
        drop(connection);

        let connection = open_cipher(&path, &key).unwrap();
        assert!(!has_root_requests(&connection).unwrap());
        let root = crate::model::fixtures::root("http://localhost/standalone");
        save_request(&connection, &root).unwrap();
        assert!(has_root_requests(&connection).unwrap());
        let root_rows = request_rows(&connection, None, "/standalone", 0, None).unwrap();
        assert_eq!(root_rows.len(), 1);
        assert_eq!(root_rows[0].id, root.id);
        let project_rows =
            request_rows(&connection, Some(&project.id), "", 0, Some("ios")).unwrap();
        assert_eq!(project_rows.len(), 1);
        assert_eq!(project_rows[0].id, request.id);
        let elapsed: u32 = connection
            .query_row(
                "SELECT elapsed FROM history WHERE request_id=?1",
                [&request.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(elapsed, 42);
        connection
            .execute("DELETE FROM projects WHERE id=?1", [&project.id])
            .unwrap();
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM history", [], |row| row
                    .get::<_, u32>(0))
                .unwrap(),
            0
        );
        assert!(has_root_requests(&connection).unwrap());
    }

    #[test]
    fn unsupported_rules_are_not_listed_or_executed() {
        let temporary = tempfile::tempdir().unwrap();
        let connection = open_cipher(&temporary.path().join("test.db"), &"ab".repeat(32)).unwrap();
        connection.execute(
            "INSERT INTO rules VALUES (?1, ?2)",
            params!["obsolete", r#"{"id":"obsolete","name":"旧规则","language":"js","code":"old","kind":"legacy"}"#],
        ).unwrap();
        let supported = Rule {
            id: "header".into(),
            name: "Header".into(),
            language: "js".into(),
            code: "function process_request(input) { return input; }".into(),
            kind: RuleKind::Header,
        };
        save_rule(&connection, &supported).unwrap();
        let listed = rules(&connection).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, supported.id);
        assert!(rule(&connection, "obsolete").is_err());
    }

    #[test]
    fn encrypted_backup_round_trip_never_copies_secrets_by_default() {
        use crate::backup;
        let temporary = tempfile::tempdir().unwrap();
        let source = open_cipher(&temporary.path().join("one.db"), &"ab".repeat(32)).unwrap();
        let target = Store(Mutex::new(
            open_cipher(&temporary.path().join("two.db"), &"cd".repeat(32)).unwrap(),
        ));
        let (mut project, mut endpoint) = crate::model::fixtures::sample();
        for kind in [RuleKind::Header, RuleKind::Params] {
            let rule = Rule {
                id: id(),
                name: "Group".into(),
                language: "js".into(),
                code: "function process_request(input) { return input; }".into(),
                kind,
            };
            save_rule(&source, &rule).unwrap();
            match kind {
                RuleKind::Header => project.transforms.header = Some(rule.id),
                RuleKind::Params => endpoint.transforms.params = Some(rule.id),
            }
        }
        endpoint.inherit_rule = false;
        save_project(&source, &project).unwrap();
        save_request(&source, &endpoint).unwrap();
        let path = temporary.path().join("backup.xapi");
        backup::export(
            &source,
            &path,
            Some(&project.id),
            "test-password".into(),
            false,
        )
        .unwrap();
        assert!(backup::import(&target, &path, "wrong-password".into()).is_err());
        assert!(
            table::<Project>(&*target.conn().unwrap(), "SELECT data FROM projects")
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            backup::import(&target, &path, "test-password".into()).unwrap(),
            1
        );
        let imported = table::<Project>(&*target.conn().unwrap(), "SELECT data FROM projects")
            .unwrap()
            .pop()
            .unwrap();
        assert!(imported.variables[0].value.is_empty());
        assert_ne!(imported.id, project.id);
        let connection = target.conn().unwrap();
        let imported_rows = request_rows(&connection, Some(&imported.id), "", 0, None).unwrap();
        let imported_request = request(&connection, &imported_rows[0].id).unwrap();
        assert_ne!(imported.transforms.header, project.transforms.header);
        assert_ne!(
            imported_request.transforms.params,
            endpoint.transforms.params
        );
        assert_eq!(
            rule(&connection, imported.transforms.header.as_deref().unwrap())
                .unwrap()
                .kind,
            RuleKind::Header
        );
        assert_eq!(
            rule(
                &connection,
                imported_request.transforms.params.as_deref().unwrap()
            )
            .unwrap()
            .kind,
            RuleKind::Params
        );
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM trusted", [], |row| row
                    .get::<_, u32>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn root_only_encrypted_backup_preserves_independent_requests() {
        use crate::backup;
        let temporary = tempfile::tempdir().unwrap();
        let source = open_cipher(&temporary.path().join("one.db"), &"ab".repeat(32)).unwrap();
        let target = Store(Mutex::new(
            open_cipher(&temporary.path().join("two.db"), &"cd".repeat(32)).unwrap(),
        ));
        let mut legacy = serde_json::to_value(crate::model::fixtures::root(
            "https://example.test/standalone",
        ))
        .unwrap();
        legacy.as_object_mut().unwrap().remove("bodyValues");
        legacy["bodyKind"] = serde_json::json!("form");
        legacy["body"] = serde_json::json!("saved text");
        legacy["fields"] = serde_json::json!([
            {"name":"field","value":"saved form","enabled":true},
            {"name":"file","value":"local file path","enabled":true,"file":true}
        ]);
        let root: Request = serde_json::from_value(legacy).unwrap();
        assert_eq!(root.body.body_values.multipart[0].value, "local file path");
        save_request(&source, &root).unwrap();
        let path = temporary.path().join("root.xapi");
        backup::export(&source, &path, None, "test-password".into(), false).unwrap();
        backup::import(&target, &path, "test-password".into()).unwrap();
        let connection = target.conn().unwrap();
        let rows = request_rows(&connection, None, "", 0, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_ne!(rows[0].id, root.id);
        assert!(rows[0].project_id.is_none() && rows[0].tag_id.is_none());
        let restored = request(&connection, &rows[0].id).unwrap();
        assert_eq!(restored.path, root.path);
        assert_eq!(restored.body.body_kind, "form");
        assert_eq!(restored.body.body_values.text, "saved text");
        assert_eq!(restored.body.body_values.form.len(), 1);
        assert_eq!(restored.body.body_values.form[0].value, "saved form");
        assert!(restored.body.body_values.multipart[0].value.is_empty());
    }
}

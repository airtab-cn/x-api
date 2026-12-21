use crate::{model::*, store};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    includes_secrets: bool,
    projects: Vec<Project>,
    requests: Vec<Request>,
    rules: Vec<Rule>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    projects: Vec<String>,
    requests: usize,
    rules: usize,
    includes_secrets: bool,
}

fn snapshot(
    connection: &Connection,
    project_id: Option<&str>,
    includes_secrets: bool,
) -> Result<Snapshot> {
    let mut projects: Vec<Project> = store::table(connection, "SELECT data FROM projects")?;
    projects.retain(|project| project_id.is_none_or(|id| project.id == id));
    let mut requests: Vec<Request> = store::table(connection, "SELECT data FROM requests")?;
    if let Some(project_id) = project_id {
        requests.retain(|request| request.project_id.as_deref() == Some(project_id));
    }
    if projects.is_empty() && requests.is_empty() {
        return Err("没有可导出的项目或接口".into());
    }
    let rule_ids: HashSet<_> = projects
        .iter()
        .flat_map(|project| project.transforms.ids())
        .chain(requests.iter().flat_map(|request| request.transforms.ids()))
        .cloned()
        .collect();
    let mut rules = store::rules(connection)?;
    if project_id.is_some() {
        rules.retain(|rule| rule_ids.contains(&rule.id));
    }
    if !includes_secrets {
        for project in &mut projects {
            for variable in project.variables.iter_mut().chain(
                project
                    .tags
                    .iter_mut()
                    .flat_map(|tag| &mut tag.environments)
                    .flat_map(|environment| &mut environment.variables),
            ) {
                if variable.secret {
                    variable.value.clear();
                }
            }
        }
    }
    for request in &mut requests {
        for field in &mut request.fields {
            if field.file {
                field.value.clear();
            }
        }
        if !includes_secrets && !request.auth_value.contains("{{") {
            request.auth_value.clear();
        }
    }
    Ok(Snapshot {
        version: if !rules.is_empty()
            || projects
                .iter()
                .any(|project| project.transforms.ids().next().is_some())
            || requests
                .iter()
                .any(|request| request.transforms.ids().next().is_some())
        {
            3
        } else if requests.iter().any(|request| request.project_id.is_none()) {
            2
        } else {
            1
        },
        includes_secrets,
        projects,
        requests,
        rules,
    })
}

pub fn export(
    connection: &Connection,
    path: &Path,
    project_id: Option<&str>,
    password: String,
    secrets: bool,
) -> Result<()> {
    let password = Zeroizing::new(password);
    if password.chars().count() < 8 {
        return Err("导出密码至少 8 个字符".into());
    }
    let snapshot = snapshot(connection, project_id, secrets)?;
    let bytes = Zeroizing::new(serde_json::to_vec(&snapshot).map_err(|_| "无法生成备份")?);
    if bytes.len() as u64 > MAX_BYTES - 64 * 1024 {
        return Err("备份超过 64 MiB 上限".into());
    }
    let directory = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or("请使用保存对话框选定位置")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "无法创建备份文件")?;
    let encryptor = age::Encryptor::with_user_passphrase(age::secrecy::SecretString::from(
        password.to_string(),
    ));
    let mut writer = encryptor
        .wrap_output(temporary.as_file_mut())
        .map_err(|_| "无法启动备份加密")?;
    writer.write_all(&bytes).map_err(|_| "无法写入备份")?;
    writer.finish().map_err(|_| "无法完成备份加密")?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|_| "无法将备份写入磁盘")?;
    temporary.persist(path).map_err(|_| "无法保存备份")?;
    Ok(())
}

fn read_snapshot(path: &Path, password: String) -> Result<Snapshot> {
    let password = Zeroizing::new(password);
    let source = File::open(path).map_err(|_| "无法打开备份")?;
    if source.metadata().map_err(|_| "无法读取备份信息")?.len() > MAX_BYTES {
        return Err("备份超过 64 MiB 上限".into());
    }
    let decryptor =
        age::Decryptor::new(source.take(MAX_BYTES + 1)).map_err(|_| "不是有效的 x-api 加密备份")?;
    if !decryptor.is_scrypt() {
        return Err("不支持此备份的加密方式".into());
    }
    let mut identity =
        age::scrypt::Identity::new(age::secrecy::SecretString::from(password.to_string()));
    identity.set_max_work_factor(20);
    let reader = decryptor
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| "密码错误、备份已损坏，或加密参数不受支持")?;
    let mut bytes = Zeroizing::new(Vec::new());
    reader
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "备份不完整或校验失败")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("备份超过 64 MiB 上限".into());
    }
    let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|_| "无法读取备份数据")?;
    if !matches!(snapshot.version, 1..=3) {
        return Err("不支持此备份版本".into());
    }
    validate_snapshot(&snapshot)?;
    Ok(snapshot)
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<()> {
    let mut projects = HashMap::new();
    for project in &snapshot.projects {
        project.validate()?;
        if projects.insert(&project.id, project).is_some() {
            return Err("备份中有重复项目".into());
        }
    }
    let mut ids = HashSet::new();
    for request in &snapshot.requests {
        let project = match &request.project_id {
            Some(id) => Some(*projects.get(id).ok_or("接口缺少所属项目")?),
            None if snapshot.version >= 2 => None,
            None => return Err("接口缺少所属项目".into()),
        };
        request.validate(project)?;
        if !ids.insert(&request.id) {
            return Err("备份中有重复接口".into());
        }
    }
    ids.clear();
    for rule in &snapshot.rules {
        rule.validate()?;
        if !ids.insert(&rule.id) {
            return Err("备份中有重复规则".into());
        }
    }
    Ok(())
}

pub fn preview(path: &Path, password: String) -> Result<Preview> {
    let snapshot = read_snapshot(path, password)?;
    Ok(Preview {
        projects: snapshot
            .projects
            .into_iter()
            .map(|project| project.name)
            .collect(),
        requests: snapshot.requests.len(),
        rules: snapshot.rules.len(),
        includes_secrets: snapshot.includes_secrets,
    })
}

pub fn import(store: &store::Store, path: &Path, password: String) -> Result<usize> {
    let mut snapshot = read_snapshot(path, password)?;
    let mut connection = store.conn()?;
    let transaction = connection.transaction().map_err(store::db_error)?;
    let existing: Vec<Project> = store::table(&transaction, "SELECT data FROM projects")?;
    let mut names: HashSet<_> = existing.into_iter().map(|project| project.name).collect();
    let mut project_ids = HashMap::new();
    let mut rule_ids = HashMap::new();
    for rule in &mut snapshot.rules {
        let new_id = id();
        rule_ids.insert(std::mem::replace(&mut rule.id, new_id), rule.id.clone());
        store::save_rule(&transaction, rule)?;
    }
    let remap_transforms = |transforms: &mut TransformRules| {
        for slot in [&mut transforms.header, &mut transforms.params] {
            *slot = slot.as_ref().and_then(|id| rule_ids.get(id)).cloned();
        }
    };
    for project in &mut snapshot.projects {
        let new_id = id();
        project_ids.insert(
            std::mem::replace(&mut project.id, new_id),
            project.id.clone(),
        );
        let base_name: String = project.name.chars().take(102).collect();
        let mut copy = 1;
        while !names.insert(project.name.clone()) {
            project.name = format!("{base_name}（副本 {copy}）");
            copy += 1;
        }
        remap_transforms(&mut project.transforms);
        store::save_project(&transaction, project)?;
    }
    for request in &mut snapshot.requests {
        request.id = id();
        if let Some(project_id) = &mut request.project_id {
            *project_id = project_ids.get(project_id).ok_or("缺少项目")?.clone();
        }
        remap_transforms(&mut request.transforms);
        for field in &mut request.fields {
            if field.file {
                field.value.clear();
            }
        }
        store::save_request(&transaction, request)?;
    }
    transaction.commit().map_err(store::db_error)?;
    Ok(snapshot.projects.len())
}

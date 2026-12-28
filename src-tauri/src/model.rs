use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub type Result<T> = std::result::Result<T, String>;
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "CONNECT", "TRACE",
];
pub const MAX_ENVIRONMENTS: usize = 10;

pub fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub show_environment: bool,
    pub show_method: bool,
    pub show_platform: bool,
    pub auto_check: bool,
    #[serde(default)]
    pub auto_save: bool,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub appearance: Appearance,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            show_environment: true,
            show_method: false,
            show_platform: true,
            auto_check: false,
            auto_save: false,
            sidebar_collapsed: false,
            appearance: Appearance::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub theme: ThemeMode,
    pub transparency: Option<u8>,
    pub accent: String,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            transparency: None,
            accent: "#ff2635".into(),
        }
    }
}

impl Appearance {
    pub fn validate(&self) -> Result<()> {
        if self.transparency.is_some_and(|value| value > 100)
            || !self.accent.strip_prefix('#').is_some_and(|hex| {
                hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
        {
            return Err("无效的外观设置".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub timeout: u64,
    pub connect_timeout: u64,
    pub redirects: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            timeout: 30,
            connect_timeout: 10,
            redirects: false,
        }
    }
}
impl Options {
    pub fn validate(&self) -> Result<()> {
        if self.timeout == 0
            || self.timeout > 3600
            || self.connect_timeout == 0
            || self.connect_timeout > self.timeout
        {
            return Err("超时须在 1 至 3600 秒之间，且连接超时不能超过请求超时".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub secret: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub variables: Vec<Variable>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub active_environment: Option<String>,
    pub environments: Vec<Environment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub tags: Vec<Tag>,
    pub default_tag: Option<String>,
    pub sort: String,
    pub options: Options,
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub transforms: TransformRules,
}

impl Project {
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        self.options.validate()?;
        if !matches!(self.sort.as_str(), "name" | "tag") {
            return Err("无效的排序方式".into());
        }
        let mut tags = HashSet::new();
        let mut names = HashSet::new();
        for tag in &self.tags {
            validate_name(&tag.name)?;
            if !tags.insert(&tag.id) || !names.insert(tag.name.trim().to_lowercase()) {
                return Err("标签不能重复".into());
            }
            if tag.environments.len() > MAX_ENVIRONMENTS {
                return Err("每个标签最多 10 个环境".into());
            }
            let mut environment_ids = HashSet::new();
            let mut environment_names = HashSet::new();
            for environment in &tag.environments {
                validate_name(&environment.name)?;
                if !environment_ids.insert(&environment.id)
                    || !environment_names.insert(environment.name.trim().to_lowercase())
                {
                    return Err("同一标签的环境不能重复".into());
                }
                if !matches!(
                    environment.kind.as_str(),
                    "test" | "stage" | "production" | "custom"
                ) {
                    return Err("无效的环境类型".into());
                }
                if !environment.base_url.trim().is_empty() {
                    base_url(&environment.base_url)?;
                }
                validate_variables(&environment.variables)?;
            }
            if tag
                .active_environment
                .as_ref()
                .is_some_and(|id| !environment_ids.contains(id))
            {
                return Err("所选环境不属于当前标签".into());
            }
        }
        if self
            .default_tag
            .as_ref()
            .is_some_and(|id| !tags.contains(id))
        {
            return Err("默认标签不属于当前项目".into());
        }
        validate_variables(&self.variables)
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 120 {
        return Err("名称须为 1 至 120 个字符".into());
    }
    Ok(())
}

fn validate_variables(variables: &[Variable]) -> Result<()> {
    let mut names = HashSet::new();
    for variable in variables {
        if variable.name.is_empty()
            || !variable
                .name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            || !names.insert(&variable.name)
        {
            return Err("变量名只能包含英文字母、数字和下划线，且不能重复".into());
        }
    }
    Ok(())
}

pub fn base_url(value: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(value.trim()).map_err(|_| "Base URL 无效")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Base URL 必须是 HTTP(S) 地址，不能包含凭据、查询参数或片段".into());
    }
    Ok(url)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub name: String,
    pub value: String,
    pub enabled: bool,
    #[serde(default)]
    pub file: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_type: Option<FormValueType>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormValueType {
    Number,
    Boolean,
    Json,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BodyValues {
    pub json: String,
    pub text: String,
    pub form: Vec<Field>,
    pub multipart: Vec<Field>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "StoredRequestBody")]
pub struct RequestBody {
    pub body_kind: String,
    pub body_values: BodyValues,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredRequestBody {
    body_kind: String,
    body_values: Option<BodyValues>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    fields: Vec<Field>,
}

impl From<StoredRequestBody> for RequestBody {
    fn from(stored: StoredRequestBody) -> Self {
        let body_values = stored.body_values.unwrap_or_else(|| {
            let mut values = BodyValues::default();
            if stored.body_kind == "json" {
                values.json = stored.body;
            } else {
                values.text = stored.body;
            }
            for field in stored.fields {
                if stored.body_kind == "multipart" || field.file {
                    values.multipart.push(field);
                } else {
                    values.form.push(field);
                }
            }
            values
        });
        Self {
            body_kind: stored.body_kind,
            body_values,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub project_id: Option<String>,
    pub tag_id: Option<String>,
    pub name: String,
    pub method: String,
    pub path: String,
    pub query: Vec<Field>,
    pub headers: Vec<Field>,
    #[serde(flatten)]
    pub body: RequestBody,
    pub auth_kind: String,
    pub auth_name: String,
    pub auth_value: String,
    pub options: Option<Options>,
    pub inherit_rule: bool,
    #[serde(default)]
    pub transforms: TransformRules,
}
impl Request {
    pub fn validate(&self, project: Option<&Project>) -> Result<()> {
        validate_name(&self.name)?;
        match (project, self.project_id.as_deref(), self.tag_id.as_deref()) {
            (None, None, None) => (),
            (Some(project), Some(project_id), Some(tag_id))
                if project.id == project_id && project.tags.iter().any(|tag| tag.id == tag_id) =>
            {
                ()
            }
            _ => return Err("项目内的接口必须绑定本项目的标签，根目录接口不绑定标签".into()),
        }
        if !METHODS.contains(&self.method.as_str()) {
            return Err("无效的 HTTP 方法".into());
        }
        if !matches!(
            self.body.body_kind.as_str(),
            "none" | "json" | "text" | "form" | "multipart"
        ) || !matches!(self.auth_kind.as_str(), "none" | "bearer" | "basic" | "key")
        {
            return Err("无效的请求格式".into());
        }
        if let Some(options) = &self.options {
            options.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestRow {
    pub id: String,
    pub project_id: Option<String>,
    pub tag_id: Option<String>,
    pub name: String,
    pub method: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub language: String,
    pub code: String,
    pub kind: RuleKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleKind {
    Header,
    Params,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TransformRules {
    pub header: Option<String>,
    pub params: Option<String>,
}

impl TransformRules {
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        self.header.iter().chain(self.params.iter())
    }
}
impl Rule {
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        if !matches!(self.language.as_str(), "js" | "python" | "bash") || self.code.len() > 131_072
        {
            return Err("不支持的规则语言或脚本过大".into());
        }
        Ok(())
    }
}

pub fn variables(project: &Project, environment: &Environment) -> HashMap<String, String> {
    project
        .variables
        .iter()
        .chain(&environment.variables)
        .map(|item| (item.name.clone(), item.value.clone()))
        .collect()
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;

    pub fn root(path: &str) -> Request {
        Request {
            id: "standalone".into(),
            name: "根目录接口".into(),
            path: path.into(),
            project_id: None,
            tag_id: None,
            inherit_rule: false,
            ..sample().1
        }
    }

    pub fn sample() -> (Project, Request) {
        let environment = |id: &str, url: &str| Environment {
            id: id.into(),
            name: "测试".into(),
            kind: "test".into(),
            base_url: url.into(),
            variables: vec![],
        };
        let project = Project {
            id: "sample".into(),
            name: "示例".into(),
            default_tag: Some("ios".into()),
            sort: "name".into(),
            tags: vec![
                Tag {
                    id: "ios".into(),
                    name: "iOS".into(),
                    icon: "apple".into(),
                    active_environment: Some("i-test".into()),
                    environments: vec![environment("i-test", "http://localhost:8001/v1")],
                },
                Tag {
                    id: "web".into(),
                    name: "Web".into(),
                    icon: "web".into(),
                    active_environment: Some("w-test".into()),
                    environments: vec![environment("w-test", "http://localhost:8002/v2")],
                },
            ],
            variables: vec![Variable {
                name: "KEY".into(),
                value: "private key".into(),
                secret: true,
            }],
            options: Options::default(),
            transforms: TransformRules::default(),
        };
        let request = Request {
            id: "orders".into(),
            name: "订单".into(),
            project_id: Some(project.id.clone()),
            tag_id: Some("ios".into()),
            method: "GET".into(),
            path: "/orders".into(),
            query: vec![],
            headers: vec![],
            body: RequestBody {
                body_kind: "none".into(),
                body_values: BodyValues::default(),
            },
            auth_kind: "none".into(),
            auth_name: String::new(),
            auth_value: String::new(),
            options: None,
            inherit_rule: true,
            transforms: TransformRules::default(),
        };
        (project, request)
    }
}

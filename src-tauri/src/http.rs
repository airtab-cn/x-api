use crate::{model::*, rules};
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE},
    Client, Url,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    time::{Duration, Instant},
};

const PREVIEW_LIMIT: usize = 1024 * 1024;
const FILE_LIMIT: u64 = 25 * 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub url: String,
    pub production: bool,
    pub environment_id: Option<String>,
    pub environment_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub status: u16,
    pub status_text: String,
    pub elapsed: u64,
    pub size: u64,
    pub truncated: bool,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Default)]
pub struct Clients(std::sync::Mutex<HashMap<(u64, bool), Client>>);

#[derive(Default, Serialize, Deserialize)]
pub struct PreRequest {
    pub params: Option<(Rule, Option<String>)>,
    pub header: Option<(Rule, Option<String>)>,
}
impl Clients {
    fn get(&self, options: &Options) -> Result<Client> {
        let mut clients = self.0.lock().map_err(|_| "HTTP 客户端不可用")?;
        let key = (options.connect_timeout, options.redirects);
        if let Some(client) = clients.get(&key) {
            return Ok(client.clone());
        }
        let redirects = if options.redirects {
            reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() < 10
                    && attempt
                        .previous()
                        .first()
                        .is_some_and(|initial| initial.origin() == attempt.url().origin())
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            })
        } else {
            reqwest::redirect::Policy::none()
        };
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(options.connect_timeout))
            .redirect(redirects)
            .build()
            .map_err(|_| "无法初始化 HTTP 客户端")?;
        if clients.len() >= 24 {
            clients.clear();
        }
        clients.insert(key, client.clone());
        Ok(client)
    }
}

fn interpolate(value: &str, variables: &HashMap<String, String>) -> Result<String> {
    let mut result = String::new();
    let mut remaining = value;
    while let Some((prefix, next)) = remaining.split_once("{{") {
        let Some((name, rest)) = next.split_once("}}") else {
            return Err("模板变量缺少右括号".into());
        };
        result.push_str(prefix);
        result.push_str(
            variables
                .get(name.trim())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| format!("变量 {} 未设置", name.trim()))?,
        );
        remaining = rest;
    }
    result.push_str(remaining);
    Ok(result)
}

fn form_value(field: &Field, variables: &HashMap<String, String>) -> Result<String> {
    let value = interpolate(&field.value, variables)?;
    let kind = match field.value_type {
        None => return Ok(value),
        Some(FormValueType::Number) => {
            if serde_json::from_str::<serde_json::Number>(&value).is_ok() {
                return Ok(value.trim().to_owned());
            }
            "有效数字"
        }
        Some(FormValueType::Boolean) => {
            if matches!(value.trim(), "true" | "false") {
                return Ok(value.trim().to_owned());
            }
            "布尔值 true 或 false"
        }
        Some(FormValueType::Json) => {
            if let Ok(json) = serde_json::from_str::<Value>(&value) {
                return Ok(json.to_string());
            }
            "合法 JSON"
        }
    };
    Err(format!("表单字段 {} 需要{}", field.name, kind))
}

fn resolve<'a>(
    project: Option<&'a Project>,
    request: &Request,
    redact: bool,
) -> Result<(Option<&'a Environment>, HashMap<String, String>, Url)> {
    let (environment, vars, mut url) = if let Some(project) = project {
        let (environment, vars, url) = resolve_environment(project, request, redact)?;
        (Some(environment), vars, url)
    } else {
        let path = request.path.trim();
        let invalid_url = "请填写完整的 HTTP(S) 地址，不能包含凭据或片段";
        let url = Url::parse(path).map_err(|_| invalid_url)?;
        if !matches!(url.scheme(), "http" | "https")
            || !path.contains("://")
            || path.contains('\\')
            || path.chars().any(char::is_control)
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid_url.into());
        }
        (None, HashMap::new(), url)
    };
    for item in request
        .query
        .iter()
        .filter(|item| item.enabled && !item.name.is_empty())
    {
        url.query_pairs_mut().append_pair(
            &interpolate(&item.name, &vars)?,
            &interpolate(&item.value, &vars)?,
        );
    }
    Ok((environment, vars, url))
}

fn resolve_environment<'a>(
    project: &'a Project,
    request: &Request,
    redact: bool,
) -> Result<(&'a Environment, HashMap<String, String>, Url)> {
    let tag = project
        .tags
        .iter()
        .find(|tag| Some(tag.id.as_str()) == request.tag_id.as_deref())
        .ok_or("请求没有有效的终端标签")?;
    let environment = tag
        .active_environment
        .as_ref()
        .and_then(|id| {
            tag.environments
                .iter()
                .find(|environment| &environment.id == id)
        })
        .ok_or("请先为当前终端选择环境")?;
    let mut vars = variables(project, environment);
    if redact {
        for variable in project.variables.iter().chain(&environment.variables) {
            if variable.secret {
                if let Some(value) = vars
                    .get_mut(&variable.name)
                    .filter(|value| !value.is_empty())
                {
                    *value = "REDACTED".into();
                }
            }
        }
    }
    let mut url = base_url(&environment.base_url)?;
    let path = request.path.trim();
    if path.starts_with("//")
        || path.contains('?')
        || path.contains('#')
        || path.contains('\\')
        || path.contains("://")
        || path.chars().any(char::is_control)
    {
        return Err("请填写相对路径，查询参数请在 Params 中配置".into());
    }
    let mut segments = url.path_segments_mut().map_err(|_| "Base URL 不支持路径")?;
    let path = path.strip_prefix('/').unwrap_or(path);
    if !path.is_empty() {
        segments.pop_if_empty();
        for segment in path.split('/') {
            let value = interpolate(segment, &vars)?;
            if matches!(value.as_str(), "." | "..") || value.chars().any(char::is_control) {
                return Err("路径中不允许使用相对目录或控制字符".into());
            }
            segments.push(&value);
        }
    }
    drop(segments);
    Ok((environment, vars, url))
}

pub fn preview(project: Option<&Project>, request: &Request) -> Result<Preview> {
    let (environment, _, url) = resolve(project, request, true)?;
    Ok(Preview {
        url: url.to_string(),
        production: environment.is_some_and(|environment| environment.kind == "production"),
        environment_id: environment.map(|environment| environment.id.clone()),
        environment_name: environment.map(|environment| environment.name.clone()),
    })
}

fn header_name(name: &str) -> Result<HeaderName> {
    let name =
        HeaderName::from_bytes(name.trim().as_bytes()).map_err(|_| "HTTP Header 名称无效")?;
    if matches!(
        name.as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "proxy-authorization"
            | "upgrade"
    ) {
        return Err("不允许覆盖传输控制 Header".into());
    }
    Ok(name)
}

fn header_value(value: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(value).map_err(|_| "HTTP Header 值无效".into())
}

fn header_input(headers: &HeaderMap) -> Result<Value> {
    let mut input = Map::new();
    for name in headers.keys() {
        let values = headers
            .get_all(name)
            .iter()
            .map(|value| {
                std::str::from_utf8(value.as_bytes())
                    .map(Value::from)
                    .map_err(|_| "Header 规则仅支持文本值")
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        input.insert(
            name.to_string(),
            match values.as_slice() {
                [value] => value.clone(),
                _ => Value::Array(values),
            },
        );
    }
    Ok(Value::Object(input))
}

fn replacement_headers(output: &Value) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, values) in output.as_object().ok_or("Header 规则必须返回对象")? {
        let name = header_name(name)?;
        if headers.contains_key(&name) {
            return Err("Header 规则返回了重复的名称（不区分大小写）".into());
        }
        if let Some(values) = values.as_array() {
            if values.is_empty() {
                return Err("空 Header 数组无效，要删除请省略该键".into());
            }
            for value in values {
                headers.append(
                    name.clone(),
                    header_value(value.as_str().ok_or("Header 数组中的值必须是字符串")?)?,
                );
            }
        } else {
            headers.insert(
                name,
                header_value(values.as_str().ok_or("Header 值必须是字符串或字符串数组")?)?,
            );
        }
    }
    Ok(headers)
}

type Pairs = Vec<(String, String)>;

fn form_dictionary(fields: &Pairs) -> Value {
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    for (name, value) in fields {
        groups.entry(name).or_default().push(value);
    }
    Value::Object(
        groups
            .into_iter()
            .map(|(name, values)| {
                let value = match values.as_slice() {
                    [single] => Value::from(*single),
                    _ => Value::from(values),
                };
                (name.to_owned(), value)
            })
            .collect(),
    )
}

struct FormReplacement(BTreeMap<String, VecDeque<String>>);

impl FormReplacement {
    fn from_output(body: &Value) -> Result<Self> {
        let fields = body.as_object().ok_or("表单 Body 必须返回字段字典")?;
        let mut result = BTreeMap::new();
        for (name, value) in fields {
            let values = value
                .as_array()
                .map_or_else(|| std::slice::from_ref(value), Vec::as_slice);
            let values = values
                .iter()
                .map(|value| match value {
                    Value::String(text) => Ok(text.clone()),
                    Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
                    _ => Err(format!(
                        "表单字段「{name}」须为字符串、数字、布尔值或这些值的数组"
                    )),
                })
                .collect::<Result<VecDeque<_>>>()?;
            result.insert(name.clone(), values);
        }
        Ok(Self(result))
    }

    fn take(&mut self, name: &str) -> Option<String> {
        self.0.get_mut(name).and_then(VecDeque::pop_front)
    }

    fn remaining(self) -> impl Iterator<Item = (String, String)> {
        self.0
            .into_iter()
            .flat_map(|(name, values)| values.into_iter().map(move |value| (name.clone(), value)))
    }
}

enum BodyOutput {
    Raw(String),
    Form(FormReplacement),
}

fn replacement_parameters(
    output: &Value,
    body_kind: &str,
) -> Result<(Option<Pairs>, Option<BodyOutput>)> {
    let output = output.as_object().ok_or("请求参数规则必须返回对象")?;
    if output
        .keys()
        .any(|key| !matches!(key.as_str(), "params" | "body"))
    {
        return Err("请求参数规则只接受 params / body 两个输出字段".into());
    }
    let pairs = |value: &Value| -> Result<Pairs> {
        serde_json::from_value(value.clone())
            .map_err(|_| "Params 必须是 [[名称, 值], ...]，名称和值都必须是字符串".into())
    };
    let params = output.get("params").map(pairs).transpose()?;
    let body = match (body_kind, output.get("body")) {
        (_, None) | ("none", Some(Value::Null)) => None,
        ("json", Some(value)) => Some(BodyOutput::Raw(value.to_string())),
        ("text", Some(Value::String(value))) => Some(BodyOutput::Raw(value.clone())),
        ("text", Some(_)) => return Err("文本 Body 必须返回字符串".into()),
        ("form" | "multipart", Some(value)) => {
            Some(BodyOutput::Form(FormReplacement::from_output(value)?))
        }
        _ => return Err("请先选择正文类型".into()),
    };
    Ok((params, body))
}

pub fn validate_rule_output(rule: &Rule, input: &Value, output: &Value) -> Result<()> {
    match rule.kind {
        RuleKind::Header => replacement_headers(output).map(|_| ()),
        RuleKind::Params => {
            replacement_parameters(output, input["bodyKind"].as_str().unwrap_or("none")).map(|_| ())
        }
    }
}

pub async fn send(
    clients: &Clients,
    project: Option<Project>,
    request: Request,
    rules: PreRequest,
    confirmed_environment: Option<String>,
) -> Result<Response> {
    let (environment, variables, mut url) = resolve(project.as_ref(), &request, false)?;
    if environment.is_some_and(|environment| {
        environment.kind == "production"
            && confirmed_environment.as_deref() != Some(environment.id.as_str())
    }) {
        return Err("正式环境请求需要确认".into());
    }
    let defaults = Options::default();
    let options = request
        .options
        .as_ref()
        .or_else(|| project.as_ref().map(|project| &project.options))
        .unwrap_or(&defaults);
    let client = clients.get(options)?;
    let method =
        reqwest::Method::from_bytes(request.method.as_bytes()).map_err(|_| "无效的 HTTP 方法")?;
    let mut headers = HeaderMap::new();
    for item in request
        .headers
        .iter()
        .filter(|item| item.enabled && !item.name.is_empty())
    {
        headers.append(
            header_name(&interpolate(&item.name, &variables)?)?,
            header_value(&interpolate(&item.value, &variables)?)?,
        );
    }
    if request.auth_kind != "none" {
        let value = interpolate(&request.auth_value, &variables)?;
        if value.is_empty() {
            return Err("认证值为空".into());
        }
        match request.auth_kind.as_str() {
            "bearer" => {
                headers.insert("authorization", header_value(&format!("Bearer {value}"))?);
            }
            "key" => {
                headers.insert(header_name(&request.auth_name)?, header_value(&value)?);
            }
            "basic" => {
                let name = interpolate(&request.auth_name, &variables)?;
                let request = client
                    .get(url.clone())
                    .basic_auth(name, Some(value))
                    .build()
                    .map_err(|_| "认证设置无效")?;
                headers.insert(
                    "authorization",
                    request
                        .headers()
                        .get("authorization")
                        .ok_or("认证 Header 无效")?
                        .clone(),
                );
            }
            _ => {}
        }
    }
    let body_kind = request.body.body_kind.as_str();
    let values = &request.body.body_values;
    let mut body = Value::Null;
    let mut raw = match body_kind {
        "json" => interpolate(&values.json, &variables)?,
        "text" => interpolate(&values.text, &variables)?,
        _ => String::new(),
    };
    if body_kind == "json" {
        body = serde_json::from_str(&raw).map_err(|_| "请求正文不是合法 JSON")?;
        headers
            .entry(CONTENT_TYPE)
            .or_insert(HeaderValue::from_static("application/json"));
    } else if body_kind == "text" {
        headers
            .entry(CONTENT_TYPE)
            .or_insert(HeaderValue::from_static("text/plain; charset=utf-8"));
    } else if body_kind == "form" {
        headers
            .entry(CONTENT_TYPE)
            .or_insert(HeaderValue::from_static(
                "application/x-www-form-urlencoded",
            ));
    }
    let mut form_fields = Vec::new();
    let multipart = body_kind == "multipart";
    let mut form_replacement = None;
    if body_kind == "form" || multipart && rules.params.is_some() {
        let fields = if multipart {
            &values.multipart
        } else {
            &values.form
        };
        for field in fields
            .iter()
            .filter(|field| field.enabled && !field.name.is_empty() && !field.file)
        {
            form_fields.push((
                interpolate(&field.name, &variables)?,
                form_value(field, &variables)?,
            ));
        }
    }
    if let Some((rule, interpreter)) = rules.params {
        let input_body = match body_kind {
            "json" => body,
            "text" => Value::from(raw.as_str()),
            "form" | "multipart" => form_dictionary(&form_fields),
            _ => Value::Null,
        };
        let query: Pairs = url.query_pairs().into_owned().collect();
        let input =
            serde_json::json!({ "params": query, "bodyKind": body_kind, "body": input_body });
        let output = rules::run(&rule, input, interpreter, rules::Diagnostics::Request).await?;
        let (params, replacement) = replacement_parameters(&output, body_kind)?;
        if let Some(params) = params {
            url.set_query(None);
            if !params.is_empty() {
                url.query_pairs_mut().extend_pairs(params);
            }
        }
        if let Some(replacement) = replacement {
            match replacement {
                BodyOutput::Raw(value) => raw = value,
                BodyOutput::Form(values) => form_replacement = Some(values),
            }
        }
    }
    if let Some((rule, interpreter)) = rules.header {
        let output = rules::run(
            &rule,
            header_input(&headers)?,
            interpreter,
            rules::Diagnostics::Request,
        )
        .await?;
        headers = replacement_headers(&output)?;
    }
    let mut builder = client
        .request(method, url)
        .headers(headers)
        .timeout(Duration::from_secs(options.timeout));
    if matches!(body_kind, "json" | "text") {
        builder = builder.body(raw);
    } else if body_kind == "form" {
        if let Some(mut replacement) = form_replacement {
            form_fields = form_fields
                .into_iter()
                .filter_map(|(name, _)| replacement.take(&name).map(|value| (name, value)))
                .collect();
            form_fields.extend(replacement.remaining());
        }
        builder = builder.form(&form_fields);
    } else if multipart {
        let mut form = reqwest::multipart::Form::new();
        let mut total = 0;
        for field in values
            .multipart
            .iter()
            .filter(|field| field.enabled && !field.name.is_empty())
        {
            let name = interpolate(&field.name, &variables)?;
            if field.file {
                let value = interpolate(&field.value, &variables)?;
                let file = std::path::Path::new(&value);
                let metadata =
                    std::fs::metadata(file).map_err(|_| "无法读取上传文件，请重新选择")?;
                if !metadata.is_file() || metadata.len() > FILE_LIMIT - total {
                    return Err("上传文件总大小不能超过 25 MiB".into());
                }
                total += metadata.len();
                let bytes = std::fs::read(file).map_err(|_| "无法读取上传文件")?;
                let file_name = file
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("file")
                    .to_string();
                form = form.part(
                    name,
                    reqwest::multipart::Part::bytes(bytes).file_name(file_name),
                );
            } else if let Some(replacement) = &mut form_replacement {
                if let Some(value) = replacement.take(&name) {
                    form = form.text(name, value);
                }
            } else {
                form = form.text(name, form_value(field, &variables)?);
            }
        }
        if let Some(replacement) = form_replacement {
            for (name, value) in replacement.remaining() {
                form = form.text(name, value);
            }
        }
        builder = builder.multipart(form);
    }
    let start = Instant::now();
    let mut response = builder.send().await.map_err(|error| {
        if error.is_timeout() {
            "请求超时"
        } else if error.is_connect() {
            "无法连接目标服务或 TLS 校验失败"
        } else {
            "HTTP 请求发送失败"
        }
    })?;
    let status = response.status();
    let response_headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                value.to_str().unwrap_or("〈二进制〉").to_string(),
            )
        })
        .collect();
    let content_length = response.content_length();
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取响应失败或超时")? {
        let remaining = PREVIEW_LIMIT - bytes.len();
        if chunk.len() > remaining {
            bytes.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    let size = content_length.unwrap_or(bytes.len() as u64);
    Ok(Response {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").into(),
        elapsed: start.elapsed().as_millis() as u64,
        size,
        truncated,
        headers: response_headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::sample;

    #[test]
    fn terminal_routes_keep_base_path_and_hide_secret_in_url() {
        let (project, mut request) = sample();
        request.path = "/orders/{{KEY}}".into();
        assert_eq!(
            preview(Some(&project), &request).unwrap().url,
            "http://localhost:8001/v1/orders/REDACTED"
        );
        assert_eq!(
            resolve(Some(&project), &request, false).unwrap().2.as_str(),
            "http://localhost:8001/v1/orders/private%20key"
        );
        request.tag_id = Some("web".into());
        assert_eq!(
            preview(Some(&project), &request).unwrap().url,
            "http://localhost:8002/v2/orders/REDACTED"
        );
        request.path = "/../elsewhere".into();
        assert!(preview(Some(&project), &request).is_err());
        request.path = "//other.example/escaped".into();
        assert!(preview(Some(&project), &request).is_err());
    }

    #[test]
    fn root_requests_use_absolute_urls_and_keep_inline_query() {
        let mut request = crate::model::fixtures::root("https://example.test/v1/orders?view=list");
        request.query.push(Field {
            name: "cAmelKey".into(),
            value: "MiXeD".into(),
            enabled: true,
            file: false,
            value_type: None,
        });
        let direct = preview(None, &request).unwrap();
        assert_eq!(
            direct.url,
            "https://example.test/v1/orders?view=list&cAmelKey=MiXeD"
        );
        assert!(!direct.production && direct.environment_id.is_none());
        for invalid in [
            "/orders",
            "file:///orders",
            "https://user:pass@example.test",
            "https://example.test/#page",
        ] {
            request.path = invalid.into();
            assert!(preview(None, &request).is_err(), "{invalid}");
        }
        request.tag_id = Some("ios".into());
        assert!(request.validate(None).is_err());
    }

    #[tokio::test]
    async fn replaces_query_body_and_headers_before_sending() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let path = format!(
            "http://{}/orders?repeat=one&repeat=two",
            listener.local_addr().unwrap()
        );
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
            }
            let headers = String::from_utf8(headers).unwrap().to_lowercase();
            assert!(headers.starts_with("post /orders?repeat=two&done=1 http/1.1\r\n"));
            assert!(!headers.contains("x-old:"));
            assert!(!headers.contains("authorization:"));
            assert!(headers.contains("x-new: bearer demo\r\n"));
            assert!(headers.contains("content-type: application/json\r\n"));
            let length = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                serde_json::json!({"updated": "before-two"})
            );
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK")
                .unwrap();
        });
        let mut request = crate::model::fixtures::root(&path);
        request.method = "POST".into();
        request.body.body_kind = "json".into();
        request.body.body_values.json = r#"{"original":"before"}"#.into();
        request.auth_kind = "bearer".into();
        request.auth_value = "demo".into();
        request.headers.push(Field {
            name: "X-Old".into(),
            value: "remove".into(),
            enabled: true,
            file: false,
            value_type: None,
        });
        let rule = |kind, code: &str| Rule {
            id: id(),
            name: "Group rule".into(),
            language: "js".into(),
            code: code.into(),
            kind,
        };
        let rules = PreRequest {
            params: Some((
                rule(
                    RuleKind::Params,
                    r#"function process_request({params, body, bodyKind}) {
                if (bodyKind !== 'json' || params.length !== 2) throw Error();
                return {params: [params[1], ['done','1']], body: {updated: body.original + '-' + params[1][1]}};
            }"#,
                ),
                None,
            )),
            header: Some((
                rule(
                    RuleKind::Header,
                    r#"function process_request(headers) {
                if (headers['x-old'] !== 'remove') throw Error();
                return {'content-type': headers['content-type'], 'x-new': headers.authorization};
            }"#,
                ),
                None,
            )),
        };
        let response = send(&Clients::default(), None, request, rules, None)
            .await
            .unwrap();
        assert_eq!(response.body, "OK");
        server.join().unwrap();
    }

    #[test]
    fn rejects_invalid_group_output_and_preserves_repeated_fields() {
        let headers =
            replacement_headers(&serde_json::json!({"x-repeat": ["first", "second"]})).unwrap();
        assert_eq!(
            header_input(&headers).unwrap(),
            serde_json::json!({"x-repeat": ["first", "second"]})
        );
        assert!(replacement_headers(&serde_json::json!({"content-length": "4"})).is_err());
        assert!(replacement_headers(
            &serde_json::json!({"X-Repeat": "upper", "x-repeat": "lower"})
        )
        .is_err());
        assert!(
            replacement_parameters(&serde_json::json!({"params": {"bad":true}}), "json").is_err()
        );
        assert!(
            replacement_parameters(&serde_json::json!({"body": ["not text"]}), "text").is_err()
        );
        assert!(replacement_parameters(
            &serde_json::json!({"body": [["legacy", "value"]]}),
            "form"
        )
        .is_err());
        assert!(replacement_parameters(
            &serde_json::json!({"body": {"tag": [["nested"]]}}),
            "multipart"
        )
        .is_err());
        let (query, body) =
            replacement_parameters(&serde_json::json!({"params": []}), "multipart").unwrap();
        assert_eq!(query, Some(vec![]));
        assert!(body.is_none());
    }

    #[test]
    fn validates_and_encodes_typed_form_values() {
        let mut field = Field {
            name: "sample".into(),
            value: "{{VALUE}}".into(),
            enabled: true,
            file: false,
            value_type: Some(FormValueType::Number),
        };
        let variables = HashMap::from([("VALUE".into(), "-2.5e3".into())]);
        assert_eq!(form_value(&field, &variables).unwrap(), "-2.5e3");
        field.value_type = Some(FormValueType::Boolean);
        assert!(form_value(&field, &variables).is_err());
        field.value = " true ".into();
        assert_eq!(form_value(&field, &variables).unwrap(), "true");
        field.value_type = Some(FormValueType::Json);
        field.value = r#"{ "sample": [1, true] }"#.into();
        assert_eq!(
            form_value(&field, &variables).unwrap(),
            r#"{"sample":[1,true]}"#
        );
        field.value = "{invalid}".into();
        assert!(form_value(&field, &variables).is_err());
    }

    fn capture_form_request() -> (String, std::thread::JoinHandle<(String, Vec<u8>)>) {
        use std::io::{BufRead, BufReader, Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/form", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut stream = BufReader::new(stream);
            let mut headers = String::new();
            loop {
                let mut line = String::new();
                assert!(stream.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                headers.push_str(&line.to_lowercase());
            }
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            stream
                .get_mut()
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
            (headers, body)
        });
        (url, server)
    }

    fn form_rule(code: &str) -> PreRequest {
        PreRequest {
            params: Some((
                Rule {
                    id: "form-rule".into(),
                    name: "Form rule".into(),
                    kind: RuleKind::Params,
                    language: "js".into(),
                    code: code.into(),
                },
                None,
            )),
            header: None,
        }
    }

    #[tokio::test]
    async fn urlencoded_sends_only_its_text_fields() {
        let (url, server) = capture_form_request();
        let mut request = crate::model::fixtures::root(&url);
        request.method = "POST".into();
        request.body.body_kind = "form".into();
        let field = |name: &str, value: &str, file| Field {
            name: name.into(),
            value: value.into(),
            enabled: true,
            file,
            value_type: None,
        };
        request.body.body_values.json = "invalid JSON".into();
        request.body.body_values.text = "{{UNSET}}".into();
        request.body.body_values.form = vec![
            field("cAmelKey", "MiXeD Value", false),
            field("tag", "red", false),
            field("flag", "remove", false),
            field("tag", "blue", false),
            field("file", "private-path", true),
        ];
        request.body.body_values.multipart = vec![field("other", "{{UNSET}}", false)];

        let response = send(
            &Clients::default(),
            None,
            request,
            form_rule(r#"function process_request({ body, bodyKind }) {
                if (bodyKind !== "form" || body.cAmelKey !== "MiXeD Value" || body.tag.join() !== "red,blue" || "file" in body) throw Error();
                return {body: { cAmelKey: body.cAmelKey, tag: ["green", "blue"], flag: [], active: true, page: 2 }};
            }"#),
            None,
        )
        .await
        .unwrap();
        assert_eq!(response.status, 200);
        let (headers, body) = server.join().unwrap();
        assert!(headers.contains("content-type: application/x-www-form-urlencoded\r\n"));
        assert_eq!(
            body,
            b"cAmelKey=MiXeD+Value&tag=green&tag=blue&active=true&page=2"
        );
    }

    #[tokio::test]
    async fn multipart_keeps_the_file_when_the_rule_replaces_a_same_name_text_field() {
        let (url, server) = capture_form_request();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("attachment.txt");
        std::fs::write(&path, "local file contents").unwrap();
        let field = |value: &str, file| Field {
            name: "tag".into(),
            value: value.into(),
            enabled: true,
            file,
            value_type: None,
        };
        let mut request = crate::model::fixtures::root(&url);
        request.method = "POST".into();
        request.body.body_kind = "multipart".into();
        request.body.body_values.multipart = vec![
            field("red", false),
            field(path.to_str().unwrap(), true),
            field("blue", false),
        ];
        let response = send(
            &Clients::default(),
            None,
            request,
            form_rule(
                r#"function process_request({ body, bodyKind }) {
                if (bodyKind !== "multipart" || body.tag.join() !== "red,blue") throw Error();
                return {body: { tag: ["first", "second"], active: false }};
            }"#,
            ),
            None,
        )
        .await
        .unwrap();
        assert_eq!(response.status, 200);
        let (headers, body) = server.join().unwrap();
        assert!(headers.contains("content-type: multipart/form-data; boundary="));
        let body = String::from_utf8(body).unwrap();
        assert_eq!(body.matches("name=\"tag\"").count(), 3);
        assert!(body.contains("filename=\"attachment.txt\"\r\n\r\nlocal file contents"));
        assert!(body.find("\r\n\r\nfirst").unwrap() < body.find("filename=").unwrap());
        assert!(body.find("filename=").unwrap() < body.find("\r\n\r\nsecond").unwrap());
        assert!(body.contains("name=\"active\"\r\n\r\nfalse"));
    }
}

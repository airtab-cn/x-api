use crate::model::{Result, Rule, RuleKind};
use hmac::{Hmac, Mac};
use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const LIMIT: u64 = 256 * 1024;

pub fn digest(rule: &Rule) -> String {
    let mut hasher = Sha256::new();
    hasher.update(rule.language.as_bytes());
    hasher.update([0]);
    hasher.update(rule.code.as_bytes());
    match rule.kind {
        RuleKind::Header => hasher.update(b"\0header"),
        RuleKind::Params => hasher.update(b"\0params"),
    }
    hex::encode(hasher.finalize())
}

fn javascript(code: String, input: String) -> Result<String> {
    let runtime = Runtime::new().map_err(|_| "无法启动 JavaScript 运行器")?;
    runtime.set_memory_limit(16 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_secs(2);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(|_| "无法初始化 JavaScript 环境")?;
    context.with(|context| {
        let global = context.globals();
        global.set("__x_api_input", input)?;
        global.set("hmac_sha256", Function::new(context.clone(), |key: String, value: String| {
            let mut hasher = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
            hasher.update(value.as_bytes());
            hex::encode(hasher.finalize().into_bytes())
        })?)?;
        global.set("sha256", Function::new(context.clone(), |value: String| {
            hex::encode(Sha256::digest(value.as_bytes()))
        })?)?;
        context.eval::<String, _>(format!(
            "JSON.stringify((function(input){{\n{code}\nreturn process_request(input);\n}})(JSON.parse(__x_api_input)))"
        ))
    }).map_err(|_| if Instant::now() >= deadline {
        "JavaScript 规则执行超时".into()
    } else {
        "JavaScript 异常；请检查 process_request 函数及返回值".into()
    })
}

async fn external(language: &str, code: &str, input: &str, interpreter: &str) -> Result<String> {
    let executable = Path::new(interpreter);
    if !executable.is_absolute() || !executable.is_file() {
        return Err("请在规则库选择本机解释器的绝对路径".into());
    }
    let directory = tempfile::tempdir().map_err(|_| "无法创建规则工作目录")?;
    let path = directory.path().join(if language == "python" {
        "process.py"
    } else {
        "process.sh"
    });
    let script = if language == "python" {
        format!("import json, sys\n_x_input = json.loads(sys.stdin.buffer.read())\n{code}\nsys.stdout.buffer.write(json.dumps(process_request(_x_input), ensure_ascii=False).encode('utf-8'))\n")
    } else {
        format!("{code}\nprocess_request\n")
    };
    std::fs::write(&path, script).map_err(|_| "无法写入临时规则")?;
    let mut command = tokio::process::Command::new(executable);
    command
        .current_dir(directory.path())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(not(target_os = "windows"))]
    command
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("LC_ALL", "en_US.UTF-8");
    #[cfg(target_os = "windows")]
    {
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command.creation_flags(0x0800_0000);
    }
    if language == "python" {
        command.arg("-I");
    } else {
        command.args(["--noprofile", "--norc"]);
    }
    let mut child = command.arg(&path).spawn().map_err(|_| "无法启动解释器")?;
    let mut stdin = child.stdin.take().ok_or("无法传入规则参数")?;
    let stdout = child.stdout.take().ok_or("无法读取规则输出")?;
    let process = async {
        let send = async {
            stdin
                .write_all(input.as_bytes())
                .await
                .map_err(|_| "无法传入规则参数")?;
            drop(stdin);
            Ok::<_, &str>(())
        };
        let read = async {
            let mut bytes = Vec::new();
            stdout
                .take(LIMIT + 1)
                .read_to_end(&mut bytes)
                .await
                .map_err(|_| "无法读取规则输出")?;
            if bytes.len() as u64 > LIMIT {
                return Err("规则输出超过 256 KiB");
            }
            Ok(bytes)
        };
        let (_, output) = tokio::try_join!(send, read)?;
        if !child.wait().await.map_err(|_| "解释器异常退出")?.success() {
            return Err("解释器执行失败；请检查脚本");
        }
        String::from_utf8(output).map_err(|_| "规则输出不是 UTF-8")
    };
    tokio::time::timeout(Duration::from_secs(4), process)
        .await
        .map_err(|_| "本机规则执行超时")?
        .map_err(str::to_string)
}

pub async fn run(rule: &Rule, input: Value, interpreter: Option<String>) -> Result<Value> {
    rule.validate()?;
    if !input.is_object() {
        return Err("规则输入必须是 JSON 对象".into());
    }
    let input = serde_json::to_string(&input).map_err(|_| "规则输入无法序列化")?;
    if input.len() as u64 > LIMIT {
        return Err("规则输入超过 256 KiB".into());
    }
    let output = if rule.language == "js" {
        let code = rule.code.clone();
        tokio::task::spawn_blocking(move || javascript(code, input))
            .await
            .map_err(|_| "JavaScript 运行器异常退出")??
    } else {
        external(
            &rule.language,
            &rule.code,
            &input,
            interpreter.as_deref().ok_or("尚未配置本机解释器")?,
        )
        .await?
    };
    if output.len() as u64 > LIMIT {
        return Err("规则输出超过 256 KiB".into());
    }
    let result: Value = serde_json::from_str(&output).map_err(|_| "规则必须输出合法 JSON")?;
    if !result.is_object() {
        return Err("规则必须输出一个 JSON 对象".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_rule_kind_changes_its_trust_digest() {
        let mut rule: Rule = serde_json::from_str(
            r#"{"id":"rule","name":"测试规则","language":"js","code":"code","kind":"header"}"#,
        )
        .unwrap();
        let header = digest(&rule);
        rule.kind = RuleKind::Params;
        assert_ne!(header, digest(&rule));
    }

    #[test]
    fn script_returns_data_and_has_no_shell_api() {
        let result = javascript(
            "function process_request(input) { return { id: input.id, shell: typeof process, hash: sha256('abc') }; }".into(),
            "{\"id\":42}".into(),
        ).unwrap();
        let value: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(value["id"], 42);
        assert_eq!(value["shell"], "undefined");
        assert_eq!(
            value["hash"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

//! Development-only JSON-lines harness for Python/Rust differential tests.
use clash_studio_backend::{config, contracts, modules, settings};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn execute(request: &Value) -> Result<Value, String> {
    let source = request["source"].as_str().unwrap_or("");
    match request["op"].as_str().unwrap_or("") {
        "parse" => config::parse_config(source),
        "compile" => config::compile_config(
            source,
            &serde_json::from_value(request.get("edits").cloned().unwrap_or(json!({})))
                .map_err(|_| "编辑参数无效".to_owned())?,
        ),
        "compose" => modules::compose(
            source,
            request["profile_id"].as_str().unwrap_or(""),
            &serde_json::from_value(request["workspace"].clone())
                .map_err(|_| "模块配置无效".to_owned())?,
        ),
        "catalogue" => Ok(config::catalogue()),
        "prepare" => {
            let preferences =
                settings::Settings::parse(request["settings"].clone()).map_err(|e| e.message())?;
            let payload = settings::prepare(
                &request["config"],
                &preferences,
                17890,
                18890,
                "synthetic-secret",
                "rule",
                request["tun"] == true,
                "mixed",
                request["linux"] == true,
            )
            .map_err(|e| e.message())?;
            config::parse_config(&payload)
        }
        "envelope" => Ok(contracts::envelope(
            request["status"]
                .as_u64()
                .ok_or("状态码无效")?
                .try_into()
                .map_err(|_| "状态码无效")?,
            request["detail"].clone(),
            request["operation_id"].as_str(),
        )),
        _ => Err("未知测试操作".into()),
    }
}
fn main() -> io::Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let response = match serde_json::from_str::<Value>(&line?) {
            Ok(request) => match execute(&request) {
                Ok(data) => json!({"ok": true, "data": data}),
                Err(error) => json!({"ok": false, "error": error}),
            },
            Err(_) => json!({"ok": false, "error": "测试请求不是有效 JSON"}),
        };
        serde_json::to_writer(&mut output, &response)?;
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}

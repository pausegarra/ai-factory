use crate::{FlowNode, Result};
use anyhow::ensure;
use serde_json::{json, Value};
use std::path::Path;
use tokio::process::Command;

pub(super) fn configure(
    command: &mut Command,
    node: &FlowNode,
    schema: &Path,
    memory: Option<&Path>,
    access: &str,
) {
    let read_only = access == "read";
    let mut deny = vec!["mcp(*)", "read_url(*)", "execute_url(*)"];
    if read_only {
        deny.extend(["write_file(*)", "command(*)"]);
    }
    // Session overrides keep Factory's permissions independent of interactive defaults.
    let settings = json!({
        "allowNonWorkspaceAccess": false,
        "toolPermission": if read_only { "request-review" } else { "proceed-in-sandbox" },
        "permissions": { "allow": [], "ask": [], "deny": deny }
    });
    command
        .args([
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
        ])
        .arg("--json-schema")
        .arg(schema)
        .arg("--sandbox")
        .arg("--settings")
        .arg(settings.to_string())
        .arg("--mode")
        .arg(if read_only { "plan" } else { "accept-edits" });
    if let Some(memory) = memory {
        command.arg("--add-dir").arg(memory);
    } else {
        command.arg("--disable-slash-commands");
    }
    if !node.model.is_empty() {
        command.arg("--model").arg(&node.model);
    }
    if !node.effort.is_empty() {
        command.arg("--effort").arg(&node.effort);
    }
}

pub(super) fn encode_prompt(agent: &str, prompt: &str) -> String {
    if agent == "antigravity" {
        format!(
            "{}\n",
            json!({"event": "user", "message": {"content": prompt}})
        )
    } else {
        prompt.to_owned()
    }
}

pub(super) fn is_terminal_event(value: &Value) -> bool {
    value["event"] == "result" && value["result"].is_object()
}

pub(super) fn conversation_id(value: &Value) -> Option<&str> {
    if value["event"] == "init" {
        value["conversation_id"].as_str()
    } else {
        None
    }
}

pub(super) fn extract_result(output: &str) -> Result<Option<String>> {
    let result = output.lines().rev().find_map(|line| {
        let value: Value = serde_json::from_str(line).ok()?;
        is_terminal_event(&value).then(|| value["result"].clone())
    });
    let Some(result) = result else {
        return Ok(None);
    };
    ensure!(
        result["status"] == "SUCCESS",
        "Antigravity did not complete successfully; see the session log"
    );
    Ok(result
        .get("structured_output")
        .filter(|value| !value.is_null())
        .map(Value::to_string)
        .or_else(|| result["response"].as_str().map(str::to_owned)))
}

use serde_json::Value;

#[derive(Default)]
pub(super) struct Document {
    pub raw: String,
    pub entries: Vec<Entry>,
    tail: usize,
    starts: Vec<usize>,
    eof: bool,
    pub offset: u64,
}

impl Document {
    pub fn raw_line(&self, index: usize) -> &str {
        let start = self.starts[index];
        let end = self
            .starts
            .get(index + 1)
            .copied()
            .unwrap_or(self.raw.len());
        self.raw[start..end]
            .strip_suffix('\n')
            .unwrap_or(&self.raw[start..end])
    }

    /// A partial final line is replaced in place when more of the stream arrives.
    /// The factory's cursor counts source bytes, which can differ from displayed bytes.
    pub fn append(&mut self, text: &str, offset: u64, eof: bool) {
        self.offset = offset;
        if text.is_empty() && eof == self.eof {
            return;
        }
        self.eof = eof;
        let old_end = self.raw.len();
        if self.tail != old_end {
            self.entries.pop();
            self.starts.pop();
        }
        self.raw.push_str(text);
        for (index, _) in text.match_indices('\n') {
            let end = old_end + index;
            self.starts.push(self.tail);
            let line = &self.raw[self.tail..end];
            self.entries
                .push(parse(line.strip_suffix('\r').unwrap_or(line)));
            self.tail = end + 1;
        }
        let tail = &self.raw[self.tail..];
        if !tail.is_empty() {
            self.starts.push(self.tail);
            self.entries.push(if eof {
                parse(tail)
            } else {
                Entry::plain("Receiving output", tail.to_owned())
            });
        }
    }
}

#[derive(Default)]
pub(super) struct Entry {
    pub title: String,
    pub metadata: Vec<String>,
    pub blocks: Vec<Block>,
}

#[derive(Default)]
pub(super) struct Block {
    pub label: &'static str,
    pub text: String,
    pub message: bool,
    pub report: Option<(String, String)>,
}

impl Entry {
    fn new(title: &str) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    fn plain(title: &str, text: String) -> Self {
        let mut entry = Self::new(title);
        entry.blocks.push(Block {
            text,
            ..Block::default()
        });
        entry
    }

    fn code(&mut self, label: &'static str, value: &Value) {
        self.blocks.push(Block {
            label,
            text: value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{value:#}")),
            ..Block::default()
        });
    }
}

fn message(text: &str) -> Block {
    let mut block = Block {
        text: nonempty(text).into(),
        message: true,
        ..Block::default()
    };
    let Ok(Value::Object(mut result)) = serde_json::from_str(text) else {
        return block;
    };
    let Some(Value::String(status)) = result.remove("status") else {
        return block;
    };
    let Some(Value::String(summary)) = result.remove("summary") else {
        return block;
    };
    if !matches!(status.as_str(), "succeeded" | "failed" | "blocked")
        || summary.trim().is_empty()
        || !result.get("artifacts").is_some_and(Value::is_array)
    {
        return block;
    }
    match (result.get("data"), result.get("data_json")) {
        (Some(Value::Object(_)), _) => {}
        (None, Some(Value::String(encoded))) => {
            if let Ok(decoded @ Value::Object(_)) = serde_json::from_str(encoded) {
                result.insert("data_json".into(), decoded);
            }
        }
        _ => return block,
    }
    block.text = summary;
    block.report = Some((status, format!("{:#}", Value::Object(result))));
    block
}

fn nonempty(text: &str) -> &str {
    if text.is_empty() {
        "Empty message"
    } else {
        text
    }
}

fn parse(line: &str) -> Entry {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Entry::plain("", line.into());
    };
    let fallback = || Entry::plain("Log entry", format!("{value:#}"));
    let item = &value["item"];
    let part = &value["part"];
    let kind = value["type"].as_str().unwrap_or_default();
    match kind {
        "item.started" | "item.updated" | "item.completed"
            if item["type"] == "command_execution" =>
        {
            let mut entry = Entry::new("Command");
            entry.metadata.push(format!("Phase: {}", &kind[5..]));
            for (field, label) in [("command", "Command"), ("aggregated_output", "Output")] {
                if let Some(content) = item.get(field) {
                    if !content.is_string() {
                        return fallback();
                    }
                    entry.code(label, content);
                }
            }
            if let Some(exit) = item.get("exit_code") {
                let Some(code) = exit.as_f64() else {
                    return fallback();
                };
                entry.metadata.push(format!("Exit code: {code}"));
                if code != 0. {
                    entry.metadata.push("Command failed".into());
                }
            }
            entry
        }
        "tool_use" => {
            let state = &part["state"];
            let Some(name) = part["tool"].as_str() else {
                return fallback();
            };
            if part["type"] != "tool" || name.trim().is_empty() || !state.is_object() {
                return fallback();
            }
            let mut entry = Entry::new(name);
            if let Some(status) = state.get("status") {
                let Some(status) = status.as_str() else {
                    return fallback();
                };
                entry.metadata.push(format!("Status: {status}"));
            }
            for (field, label) in [("input", "Input"), ("output", "Output"), ("error", "Error")] {
                if let Some(content) = state.get(field) {
                    entry.code(label, content);
                }
            }
            entry
        }
        "error" | "turn.failed" => {
            let error = [
                &value["message"],
                &value["error"],
                &value["error"]["message"],
            ]
            .into_iter()
            .find_map(Value::as_str);
            Entry::plain(
                "Error",
                error
                    .map(|s| nonempty(s).to_owned())
                    .unwrap_or_else(|| format!("{value:#}")),
            )
        }
        "thread.started" | "turn.started" | "turn.completed" | "step_start" | "step_finish" => {
            let mut entry = Entry::new(match kind {
                "thread.started" => "Thread started",
                "turn.started" => "Turn started",
                "turn.completed" => "Turn completed",
                "step_start" => "Step started",
                _ => "Step finished",
            });
            for (field, label) in [("thread_id", "Thread"), ("sessionID", "Session")] {
                if let Some(val) = value.get(field) {
                    let Some(id) = val.as_str() else {
                        return fallback();
                    };
                    entry.metadata.push(format!("{label}: {id}"));
                }
            }
            entry
        }
        _ => {
            let agent = kind == "item.completed" && item["type"] == "agent_message";
            let mut entry = Entry::new(if agent || kind == "text" {
                "Agent message"
            } else {
                "Agent output"
            });
            for (source, required) in [(part, kind == "text"), (item, agent)] {
                match source.get("text") {
                    Some(Value::String(text)) => entry.blocks.push(message(text)),
                    None if !required => (),
                    _ => return fallback(),
                }
            }
            if entry.blocks.is_empty() {
                fallback()
            } else {
                entry
            }
        }
    }
}

pub(super) fn preview(text: &str) -> &str {
    let line_end = text
        .match_indices('\n')
        .nth(11)
        .map(|(i, _)| i)
        .filter(|&i| i + 1 < text.len())
        .unwrap_or(text.len());
    let limit = text
        .char_indices()
        .nth(1200)
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    let end = limit.min(line_end);
    let slice = &text[..end];
    if text[end..].starts_with('\n') {
        slice.strip_suffix('\r').unwrap_or(slice)
    } else {
        slice
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn streams_split_json_without_replaying_prior_lines() {
        let mut log = Document::default();
        log.append("a\r\n{\"type\":\"text\",", 101, false);
        assert_eq!(log.entries[1].title, "Receiving output");
        log.append("\"part\":{\"text\":\"🚀\"}}", 124, true);
        assert_eq!(log.offset, 124);
        assert_eq!(log.entries[1].blocks[0].text, "🚀");
        log.append("\n\nend", 130, true);
        assert_eq!(log.entries.len(), 4);
        assert_eq!(log.raw_line(3), "end");
        assert_eq!(log.entries[0].blocks[0].text, "a");
        assert_eq!(log.entries[2].blocks[0].text, "");
        assert!(log.raw.starts_with("a\r\n"));
    }

    #[test]
    fn preview_preserves_unicode_and_crlf() {
        assert_eq!(preview(&"🚀".repeat(1201)), "🚀".repeat(1200));
        assert_eq!(
            preview(&"x\r\n".repeat(13)),
            format!("{}x", "x\r\n".repeat(11))
        );
    }

    #[test]
    fn identifies_tools_and_keeps_malformed_records_visible() {
        let command = json!({"type":"item.completed","item":{"type":"command_execution","command":"ls","exit_code":1}});
        let entry = parse(&command.to_string());
        assert_eq!(
            entry.metadata,
            ["Phase: completed", "Exit code: 1", "Command failed"]
        );
        assert_eq!(entry.blocks[0].text, "ls");
        let tool = json!({"type":"tool_use","part":{"type":"tool","tool":"read","state":{"output":"done"}}});
        assert_eq!(parse(&tool.to_string()).blocks[0].text, "done");
        let invalid = json!({"type":"text","part":{"text":42}});
        assert_eq!(
            parse(&invalid.to_string()).blocks[0].text,
            format!("{invalid:#}")
        );
        assert_eq!(parse("{broken").blocks[0].text, "{broken");
    }

    #[test]
    fn recognizes_only_complete_agent_reports() {
        let report = json!({"status":"failed","summary":"Run failed","artifacts":[],"data_json":"{\"a\":2}"});
        let block = message(&report.to_string());
        assert_eq!(block.text, "Run failed");
        assert!(block.report.unwrap().1.contains("\"a\": 2"));
        assert!(message("{\"status\":\"succeeded\"}").report.is_none());
    }
}

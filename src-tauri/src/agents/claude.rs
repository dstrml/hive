use super::usage::{ClaudeContext, Weekly};
use super::{Command, Driver, Permission, Request, Session, completions, err, json, string};
use std::io::Write;
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(super) fn configure(
    cmd: &mut Command,
    req: &Request,
    session: &Session,
) -> Result<Option<NamedTempFile>, String> {
    cmd.args([
        "--print",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        match req.permission {
            Permission::Default => "default",
            Permission::Plan => "plan",
            Permission::AcceptEdits => "acceptEdits",
            Permission::Auto => "auto",
            Permission::DontAsk => "dontAsk",
            Permission::BypassPermissions => "bypassPermissions",
        },
    ]);
    if let Some(id) = &session.remote_id {
        cmd.arg(format!("--resume={id}"));
    }
    if !req.model.is_empty() {
        cmd.arg(format!("--model={}", req.model));
    }
    if !req.effort.is_empty() {
        cmd.arg(format!("--effort={}", req.effort));
    }
    let Some(prompt) = req.system_prompt() else {
        return Ok(None);
    };
    let mut file = NamedTempFile::new().map_err(err)?;
    file.write_all(prompt.as_bytes()).map_err(err)?;
    cmd.args([
        "--system-prompt-snapshot=off",
        "--append-system-prompt-file",
    ])
    .arg(file.path());
    Ok(Some(file))
}

impl Driver<'_> {
    pub(super) async fn claude(&mut self, req: &Request) -> Result<(), String> {
        let refs = completions::mentions(&req.prompt);
        let mut text = req.text(self.session);
        if refs.is_empty() {
            self.send(json!({
                "type":"control_request","request_id":"init","request":{"subtype":"initialize"}
            }))
            .await?;
        } else {
            let commands = self.list_claude_commands().await?;
            text = completions::with_skills(text, &refs, &commands);
        }
        self.send(json!({
            "type":"user","uuid":Uuid::new_v4().to_string(),"parent_tool_use_id":null,
            "message":{"role":"user","content":text}
        }))
        .await?;
        let mut streamed = false;
        let mut text_seen = false;
        let mut context = ClaudeContext::default();
        loop {
            let frame = self.next().await?;
            if !frame["parent_tool_use_id"].is_null() {
                continue;
            }
            if self.session.remote_id.is_none()
                && let Some(id) = frame["session_id"].as_str().filter(|id| !id.is_empty())
            {
                self.session.remote_id = Some(id.into());
            }
            let event = &frame["event"];
            match string(&frame["type"]) {
                "rate_limit_event" => self
                    .output
                    .weekly_usage(Weekly::claude_event(&frame["rate_limit_info"])),
                "stream_event" if event["delta"]["type"] == "text_delta" => {
                    streamed = true;
                    text_seen = true;
                    self.output.delta(string(&event["delta"]["text"]));
                }
                "assistant" => {
                    context.update(&frame["message"]);
                    for block in frame["message"]["content"].as_array().into_iter().flatten() {
                        match string(&block["type"]) {
                            "text" => {
                                if !streamed {
                                    self.output.delta(string(&block["text"]));
                                }
                                self.output.delta("\n\n");
                                streamed = false;
                                text_seen = true;
                            }
                            "tool_use" => self.output.tool(string(&block["name"]), &block["input"]),
                            _ => {}
                        }
                    }
                }
                "result" => {
                    context.report(self.output, &frame["modelUsage"]);
                    if frame["is_error"] == true {
                        return Err(frame["result"]
                            .as_str()
                            .or_else(|| frame["errors"][0].as_str())
                            .unwrap_or("Claude could not finish this request.")
                            .into());
                    }
                    if !text_seen {
                        self.output.delta(string(&frame["result"]));
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    }
}

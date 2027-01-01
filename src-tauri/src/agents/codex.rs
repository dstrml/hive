use super::usage::Weekly;
use super::{
    Block, Driver, Output, Permission, Request, Value, completions, info, json, result, string,
};
use std::collections::{HashMap, HashSet};

pub(super) fn search_detail(item: &Value) -> String {
    fn add<'a>(lines: &mut Vec<&'a str>, field: &'a Value) {
        let value = string(field).trim();
        if !value.is_empty() && !lines.contains(&value) {
            lines.push(value);
        }
    }

    let action = &item["action"];
    let mut lines = Vec::new();
    for query in action["queries"].as_array().into_iter().flatten() {
        add(&mut lines, query);
    }
    if lines.is_empty() {
        add(&mut lines, &action["query"]);
    }
    for field in [&action["pattern"], &action["url"], &item["url"]] {
        add(&mut lines, field);
    }
    if lines.is_empty() {
        add(&mut lines, &item["query"]);
    }
    if lines.is_empty() {
        for result in item["results"].as_array().into_iter().flatten() {
            add(&mut lines, &result["url"]);
        }
    }
    lines.join("\n")
}

fn web_search(output: &mut Output, searches: &mut HashMap<String, usize>, item: &Value) {
    let id = string(&item["id"]);
    let detail = search_detail(item);
    if let Some(&index) = searches.get(id) {
        output.update_tool(index, &detail);
    } else if !id.is_empty() || !detail.is_empty() {
        if !id.is_empty() {
            searches.insert(id.to_owned(), output.blocks.len());
        }
        output.tool("Search the web", &Value::String(detail));
    }
}

fn native_command(prompt: &str) -> Result<Option<(&'static str, Value)>, String> {
    let (name, args) = prompt
        .split_once(char::is_whitespace)
        .unwrap_or((prompt, ""));
    let args = args.trim();
    match name {
        "/compact" if !args.is_empty() => Err("Codex /compact takes no arguments.".into()),
        "/compact" => Ok(Some(("thread/compact/start", json!({})))),
        "/review" => {
            let target = if args.is_empty() {
                json!({"type":"uncommittedChanges"})
            } else {
                json!({"type":"custom", "instructions":args})
            };
            Ok(Some((
                "review/start",
                json!({"delivery":"inline", "target":target}),
            )))
        }
        _ => Ok(None),
    }
}

impl Driver<'_> {
    async fn answer_codex_questions(&mut self, questions: &[Value]) -> Result<String, String> {
        let mut replies = Vec::new();
        for question in questions {
            let title = string(&question["title"]);
            let answer = self.ask(title, &Value::Null, Some(question)).await?;
            let (label, text) = if answer.allow {
                ("Answered question", answer.text)
            } else {
                ("Skipped question", "Skipped. No approval given.".into())
            };
            self.output
                .tool(label, &Value::String(format!("{title}\n{text}")));
            replies.push(json!({"question":title,"answer":text}));
        }
        Ok(format!(
            "Continue the task with these answers to your questions:\n{}",
            json!(replies)
        ))
    }

    pub(super) async fn initialize_codex(&mut self) -> Result<(), String> {
        self.rpc(
            1,
            "initialize",
            json!({"clientInfo":info(),"capabilities":{"experimentalApi":true}}),
        )
        .await?;
        self.send(json!({"method":"initialized"})).await
    }

    pub(super) async fn codex(&mut self, req: &Request) -> Result<(), String> {
        let (sandbox, sandbox_type) = match req.permission {
            Permission::Plan => ("read-only", "readOnly"),
            Permission::BypassPermissions => ("danger-full-access", "dangerFullAccess"),
            Permission::Default | Permission::Auto | Permission::DontAsk => {
                ("workspace-write", "workspaceWrite")
            }
            Permission::AcceptEdits => {
                return Err("Accept edits is only available for Claude.".into());
            }
        };
        let approval_policy = match req.permission {
            Permission::DontAsk | Permission::BypassPermissions => "never",
            _ => "on-request",
        };
        let reviewer = if req.permission == Permission::Auto {
            "auto_review"
        } else {
            "user"
        };
        let native = native_command(&req.prompt)?;
        let compact = matches!(&native, Some(("thread/compact/start", _)));
        if compact && self.session.remote_id.is_none() {
            return Err("Start a conversation before using /compact.".into());
        }
        if native.is_some() && !req.files.is_empty() {
            return Err("Send files separately from Codex commands.".into());
        }
        self.initialize_codex().await?;
        let mut text = req.text(self.session);
        let mut refs = completions::mentions(&req.prompt);
        let alias = req
            .prompt
            .split_whitespace()
            .next()
            .and_then(|word| word.strip_prefix('/'))
            .filter(|name| native.is_none() && completions::valid_name(name));
        if let Some(name) = alias
            && !refs.contains(&name)
        {
            refs.insert(0, name);
        }
        let mut input = Vec::new();
        if !refs.is_empty() {
            let skills = self.list_codex_skills().await?;
            for name in refs {
                if let Some(skill) = skills.iter().find(|s| s.name == name) {
                    if Some(name) == alias {
                        text.replace_range(..1, "$");
                    }
                    input.push(json!({"type":"skill","name":name,"path":skill.path}));
                }
            }
            if native.is_some() && !input.is_empty() {
                return Err("Send skills separately from Codex commands.".into());
            }
        }
        input.insert(0, json!({"type":"text","text":text}));
        let mut start = json!({
            "cwd":self.session.cwd,
            "config":{"features.default_mode_request_user_input":true},
            "approvalPolicy":approval_policy,
            "approvalsReviewer":reviewer,
            "sandbox":sandbox,
        });
        if !req.model.is_empty() {
            start["model"] = json!(req.model);
        }
        if let Some(prompt) = req.system_prompt() {
            start["developerInstructions"] = json!(prompt);
        }
        let method = match &self.session.remote_id {
            Some(id) => {
                start["threadId"] = json!(id);
                "thread/resume"
            }
            None => "thread/start",
        };
        let thread = self.rpc(2, method, start).await?;
        let id = thread["thread"]["id"]
            .as_str()
            .ok_or("Codex did not return a thread ID.")?;
        if self
            .session
            .remote_id
            .as_deref()
            .is_some_and(|original| original != id)
        {
            return Err("Codex returned a different thread. The message was not sent.".into());
        }
        self.session.remote_id = Some(id.into());
        let (method, mut turn) = native.unwrap_or_else(|| {
            (
                "turn/start",
                json!({
                    "input":input,
                    "additionalContext":{"hive.questions":{
                        "kind":"application",
                        "value":"When you need the user to choose between options, use the available request_user_input or request_user_input_async tool and wait for their answer before continuing."
                    }},
                    "approvalPolicy":approval_policy,
                    "approvalsReviewer":reviewer,
                    "sandboxPolicy":{"type":sandbox_type},
                }),
            )
        });
        turn["threadId"] = json!(id);
        if method == "turn/start" && !req.effort.is_empty() {
            turn["effort"] = json!(req.effort);
        }
        if method == "turn/start" && !req.model.is_empty() {
            turn["model"] = json!(req.model);
        }
        self.send(json!({"id":3,"method":method,"params":turn}))
            .await?;
        let mut streamed = HashSet::new();
        let mut searches = HashMap::new();
        let mut questions = Vec::new();
        loop {
            let frame = self.next().await?;
            if frame["id"] == 3 {
                let r = result(&frame)?;
                if let Some(id) = r["turn"]["id"].as_str() {
                    self.turn_id = Some(id.to_owned());
                }
                continue;
            }
            let p = &frame["params"];
            if p["threadId"].as_str().is_some_and(|tid| tid != id) {
                continue;
            }
            let item = &p["item"];
            match string(&frame["method"]) {
                "account/rateLimits/updated" => self.output.weekly_usage(Weekly::codex(p)),
                "thread/tokenUsage/updated" => self.output.codex_usage(&p["tokenUsage"]),
                "turn/started" => self.turn_id = p["turn"]["id"].as_str().map(str::to_owned),
                "item/completed"
                    if method == "turn/start"
                        && item["type"] == "agentMessage"
                        && let Some(batch) = item["questions"].as_array()
                        && batch.iter().any(|q| !string(&q["title"]).trim().is_empty()) =>
                {
                    if questions.is_empty() {
                        let turn_id = p["turnId"]
                            .as_str()
                            .or(self.turn_id.as_deref())
                            .ok_or("Codex did not identify the turn asking the question.")?;
                        self.send(json!({"id":4,"method":"turn/interrupt","params":{
                            "threadId":id,"turnId":turn_id
                        }}))
                        .await?;
                    }
                    questions.extend(
                        batch
                            .iter()
                            .filter(|q| !string(&q["title"]).trim().is_empty())
                            .cloned(),
                    );
                }
                "item/agentMessage/delta" | "item/plan/delta" => {
                    streamed.insert(string(&p["itemId"]).to_owned());
                    self.output.delta(string(&p["delta"]));
                }
                "item/started" | "item/completed" if item["type"] == "webSearch" => {
                    web_search(self.output, &mut searches, item);
                }
                "item/started" => match string(&item["type"]) {
                    "commandExecution" => self.output.tool("Run command", &item["command"]),
                    "fileChange" => self.output.tool("Edit files", &item["changes"]),
                    "mcpToolCall" | "dynamicToolCall" => {
                        self.output.tool(string(&item["tool"]), &item["arguments"])
                    }
                    _ => {}
                },
                "item/completed"
                    if matches!(
                        string(&item["type"]),
                        "agentMessage" | "plan" | "exitedReviewMode"
                    ) =>
                {
                    let text = item["review"]
                        .as_str()
                        .unwrap_or_else(|| string(&item["text"]));
                    let repeated = method == "review/start" && self.output.blocks.iter()
                        .any(|block| matches!(block, Block::Text {text: previous} if previous.trim() == text.trim()));
                    if !repeated && !streamed.contains(string(&item["id"])) {
                        self.output.delta(text);
                    }
                    self.output.delta("\n\n");
                }
                "turn/completed"
                    if !questions.is_empty()
                        && matches!(
                            string(&p["turn"]["status"]),
                            "interrupted" | "cancelled" | "completed"
                        ) =>
                {
                    self.turn_id = None;
                    let reply = self.answer_codex_questions(&questions).await?;
                    questions.clear();
                    streamed.clear();
                    searches.clear();
                    turn["input"] = json!([{"type":"text","text":reply}]);
                    self.send(json!({"id":3,"method":method,"params":turn}))
                        .await?;
                }
                "turn/completed" => {
                    let turn = &p["turn"];
                    for item in turn["items"].as_array().into_iter().flatten() {
                        let key = string(&item["id"]);
                        let known = searches.get(key).is_some_and(|&i| {
                            matches!(&self.output.blocks[i], Block::Tool { detail, .. } if !detail.is_empty())
                        });
                        if item["type"] == "webSearch" && !key.is_empty() && !known {
                            web_search(self.output, &mut searches, item);
                        }
                    }
                    if matches!(
                        string(&turn["status"]),
                        "failed" | "interrupted" | "cancelled"
                    ) || !turn["error"].is_null()
                    {
                        return Err(turn["error"]["message"]
                            .as_str()
                            .unwrap_or("Codex stopped before finishing.")
                            .into());
                    }
                    if compact && self.output.blocks.is_empty() {
                        self.output.delta("Conversation compacted.");
                    }
                    return Ok(());
                }
                "error" if p["willRetry"] != true => {
                    return Err(p["error"]["message"]
                        .as_str()
                        .unwrap_or("Codex reported an error.")
                        .into());
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_details_handle_queries_pages_and_empty_actions() {
        assert_eq!(search_detail(&json!({"query": "  " , "action":null})), "");
        assert_eq!(search_detail(&json!({"query":"weather"})), "weather");
        assert_eq!(
            search_detail(&json!({"action":{"type":"search","query":"weather"}})),
            "weather"
        );
        assert_eq!(
            search_detail(&json!({"action":{"type":"search","queries":["a","b","a"," "]}})),
            "a\nb"
        );
        assert_eq!(
            search_detail(&json!({"action":{"type":"openPage","url":"https://example.com"}})),
            "https://example.com"
        );
        assert_eq!(
            search_detail(
                &json!({"action":{"type":"findInPage","pattern":"example","url":"https://example.com"}})
            ),
            "example\nhttps://example.com"
        );
        assert_eq!(
            search_detail(&json!({"results":[{"url":"https://example.com"}]})),
            "https://example.com"
        );
    }

    #[test]
    fn review_and_compact_use_native_actions_only_for_exact_command_names() {
        assert_eq!(
            native_command("/review").unwrap().unwrap().1["target"]["type"],
            "uncommittedChanges"
        );
        let (method, params) = native_command("/review inspect the patch")
            .unwrap()
            .unwrap();
        assert_eq!(method, "review/start");
        assert_eq!(params["target"]["instructions"], "inspect the patch");
        assert_eq!(
            native_command("/compact").unwrap().unwrap().0,
            "thread/compact/start"
        );
        assert!(native_command("/compact later").is_err());
        assert!(native_command("/review/file").unwrap().is_none());
    }
}

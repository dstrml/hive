use super::{Answer, Driver, Event, Value, display, err, json, string};
use uuid::Uuid;

impl Driver<'_> {
    pub(super) async fn ask(
        &mut self,
        title: &str,
        detail: &Value,
        choices: Option<&Value>,
    ) -> Result<Answer, String> {
        let id = Uuid::new_v4().to_string();
        let options = choices
            .and_then(|q| q["options"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_str().or_else(|| o["label"].as_str()))
            .map(str::to_owned)
            .collect();
        self.output
            .channel
            .send(Event::Approval {
                id: id.clone(),
                title: title.into(),
                detail: display(detail),
                options,
                question: choices.is_some(),
            })
            .map_err(err)?;
        while let Some(answer) = self.answers.recv().await {
            if answer.id == id {
                self.output.channel.send(Event::Ready).map_err(err)?;
                return Ok(answer);
            }
        }
        Err("The request was cancelled.".into())
    }

    pub(super) async fn rpc_reply(&mut self, frame: &Value) -> Result<Value, String> {
        let id = &frame["id"];
        let params = &frame["params"];
        let method = string(&frame["method"]);
        let response = match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                let title = if method.contains("commandExecution") {
                    "Allow this command?"
                } else {
                    "Allow these file changes?"
                };
                let mut detail = params.clone();
                if let Some(detail) = detail.as_object_mut() {
                    for key in [
                        "threadId",
                        "turnId",
                        "itemId",
                        "approvalId",
                        "availableDecisions",
                        "commandActions",
                    ] {
                        detail.remove(key);
                    }
                    detail.retain(|_, v| !v.is_null());
                }
                let approved = self.ask(title, &detail, None).await?.allow;
                json!({"decision": if approved { "accept" } else { "decline" }})
            }
            "item/permissions/requestApproval" => {
                let approved = self
                    .ask("Grant access for this turn?", params, None)
                    .await?
                    .allow;
                if approved {
                    json!({"permissions":params["permissions"],"scope":"turn"})
                } else {
                    json!({"permissions":{}})
                }
            }
            "item/tool/requestUserInput" => {
                let mut answers = json!({});
                for q in params["questions"].as_array().into_iter().flatten() {
                    let answer = self
                        .ask(string(&q["question"]), &Value::Null, Some(q))
                        .await?;
                    let values: Vec<String> =
                        answer.allow.then_some(answer.text).into_iter().collect();
                    answers[string(&q["id"])] = json!({"answers":values});
                }
                json!({"answers":answers})
            }
            "session/request_permission" => {
                let options = params["options"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let find = |kind: &str| {
                    options
                        .iter()
                        .find(|o| o["kind"] == kind)
                        .and_then(|o| o["optionId"].as_str())
                };
                let allow = find("allow_once");
                let tool = &params["toolCall"];
                let title = format!("Allow {}?", tool["title"].as_str().unwrap_or("this action"));
                let detail = tool.get("rawInput").unwrap_or(tool);
                let selected = if allow.is_some() && self.ask(&title, detail, None).await?.allow {
                    allow
                } else {
                    find("reject_once")
                };
                match selected {
                    Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
                    None => json!({"outcome":{"outcome":"cancelled"}}),
                }
            }
            _ => {
                return Ok(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported request"}}),
                );
            }
        };
        Ok(json!({"jsonrpc":"2.0","id":id,"result":response}))
    }

    pub(super) async fn claude_reply(&mut self, frame: &Value) -> Result<Value, String> {
        let id = &frame["request_id"];
        let request = &frame["request"];
        let mut input = request["input"].clone();
        let tool = string(&request["tool_name"]);
        let reply = match string(&request["subtype"]) {
            "can_use_tool" if tool == "AskUserQuestion" => {
                let mut answers = json!({});
                for q in input["questions"].as_array().into_iter().flatten() {
                    let key = string(&q["question"]);
                    let answer = self.ask(key, &Value::Null, Some(q)).await?;
                    if answer.allow {
                        answers[key] = json!(answer.text);
                    }
                }
                input["answers"] = answers;
                json!({"behavior":"allow","updatedInput":input})
            }
            "can_use_tool" => {
                let answer = self.ask(&format!("Allow {tool}?"), &input, None).await?;
                if answer.allow {
                    json!({"behavior":"allow","updatedInput":input})
                } else {
                    json!({"behavior":"deny","message":"User declined."})
                }
            }
            "elicitation" => json!({"action":"decline"}),
            _ => {
                return Ok(
                    json!({"type":"control_response","response":{"subtype":"error","request_id":id,"error":"Unsupported request"}}),
                );
            }
        };
        Ok(
            json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":reply}}),
        )
    }
}

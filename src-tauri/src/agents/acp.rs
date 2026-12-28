use super::{Driver, Request, Value, completions, info, json, result, string};

impl Driver<'_> {
    pub(super) async fn initialize_acp(&mut self) -> Result<Value, String> {
        self.rpc(1, "initialize", json!({
            "protocolVersion":1, "clientInfo":info(),
            "clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}
        })).await
    }

    pub(super) async fn acp(&mut self, req: &Request) -> Result<(), String> {
        let mut text = req.text(self.session);
        let init = self.initialize_acp().await?;
        let mut params = json!({"cwd":self.session.cwd,"mcpServers":[]});
        let method = match &self.session.remote_id {
            Some(id) => {
                params["sessionId"] = json!(id);
                if init["agentCapabilities"]["sessionCapabilities"]["resume"].is_object() {
                    "session/resume"
                } else {
                    "session/load"
                }
            }
            None => "session/new",
        };
        let session = self.rpc(2, method, params).await?;
        let id = session["sessionId"]
            .as_str()
            .or(self.session.remote_id.as_deref())
            .ok_or("The agent did not return a session ID.")?
            .to_owned();
        if self
            .session
            .remote_id
            .as_ref()
            .is_some_and(|original| original != &id)
        {
            return Err("The agent returned a different session. The message was not sent.".into());
        }
        self.session.remote_id = Some(id.clone());
        if !req.model.is_empty() {
            let config = session["configOptions"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|o| o["category"] == "model");
            if let Some(option) = config {
                self.rpc(
                    3,
                    "session/set_config_option",
                    json!({"sessionId":id,"configId":option["id"],"value":req.model}),
                )
                .await?;
            } else {
                self.rpc(
                    3,
                    "session/set_model",
                    json!({"sessionId":id,"modelId":req.model}),
                )
                .await?;
            }
        }
        let refs = completions::mentions(&req.prompt);
        if !refs.is_empty() {
            let skills = completions::local_skills(req.agent, &self.session.cwd).await?;
            text = completions::with_skills(text, &refs, &skills);
        }
        self.send(json!({
            "jsonrpc":"2.0","id":4,"method":"session/prompt",
            "params":{"sessionId":id,"prompt":[{"type":"text","text":text}]}
        }))
        .await?;
        loop {
            let frame = self.next().await?;
            if frame["id"] == 4 {
                let reply = result(&frame)?;
                return match string(&reply["stopReason"]) {
                    "end_turn" | "" => Ok(()),
                    reason => Err(format!("The agent stopped ({reason}).")),
                };
            }
            if frame["method"] != "session/update" || frame["params"]["sessionId"] != id {
                continue;
            }
            let update = &frame["params"]["update"];
            match string(&update["sessionUpdate"]) {
                "agent_message_chunk" => self.output.delta(string(&update["content"]["text"])),
                "tool_call" => self.output.tool(
                    update["title"].as_str().unwrap_or("Use tool"),
                    &update["rawInput"],
                ),
                _ => {}
            }
        }
    }
}

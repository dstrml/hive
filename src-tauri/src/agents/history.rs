mod claude;

use super::{Agent, Block, Driver, Value, codex, display, err, json, probe::Probe, result, string};
use crate::store::Turn;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::time::timeout;
use uuid::Uuid;

pub struct Summary {
    pub id: String,
    pub title: String,
    pub updated: i64,
}

fn title(value: &str) -> String {
    value
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect()
}

fn timestamp(value: &Value) -> i64 {
    if let Some(number) = value.as_i64() {
        return if number > 10_000_000_000 {
            number / 1000
        } else {
            number
        };
    }
    OffsetDateTime::parse(string(value), &Rfc3339)
        .map(|t| t.unix_timestamp())
        .unwrap_or_default()
}

fn same_directory(path: &str, cwd: &Path) -> bool {
    let path = Path::new(path);
    path.is_absolute() && (path == cwd || dunce::canonicalize(path).is_ok_and(|p| p == cwd))
}

fn summary(row: &Value, cwd: &Path, codex: bool) -> Option<Summary> {
    if !same_directory(string(&row["cwd"]), cwd)
        || !row["parentThreadId"].is_null()
        || !row["attachedToThreadId"].is_null()
        || row["ephemeral"] == true
        || row["archived"] == true
    {
        return None;
    }
    let id = string(&row[if codex { "id" } else { "sessionId" }]);
    let label = if codex && string(&row["name"]).trim().is_empty() {
        &row["preview"]
    } else {
        &row[if codex { "name" } else { "title" }]
    };
    let title = title(string(label));
    if id.is_empty() || (codex && title.is_empty()) {
        return None;
    }
    Some(Summary {
        id: id.into(),
        title: if title.is_empty() {
            "Untitled chat".into()
        } else {
            title
        },
        updated: timestamp(&row["updatedAt"]),
    })
}

pub async fn list(agent: Agent, cwd: PathBuf) -> Result<Vec<Summary>, String> {
    if agent == Agent::Claude {
        return tokio::task::spawn_blocking(move || claude::list(&cwd))
            .await
            .map_err(err)?;
    }
    timeout(Duration::from_secs(20), async {
        let mut probe = Probe::start(agent, cwd)?;
        let sessions = probe.driver().list_sessions(agent).await?;
        probe.close().await;
        Ok(sessions)
    })
    .await
    .map_err(|_| "Chat discovery timed out.".to_owned())?
}

pub async fn load(agent: Agent, cwd: PathBuf, id: String) -> Result<Vec<Turn>, String> {
    let turns = if agent == Agent::Claude {
        tokio::task::spawn_blocking(move || claude::load(&cwd, &id))
            .await
            .map_err(err)??
    } else {
        timeout(Duration::from_secs(60), async {
            let mut probe = Probe::start(agent, cwd)?;
            let turns = if agent == Agent::Codex {
                probe.driver().codex_history(&id).await?
            } else {
                probe.driver().acp_history(&id).await?
            };
            probe.close().await;
            Ok::<_, String>(turns)
        })
        .await
        .map_err(|_| "Loading the conversation timed out.".to_owned())??
    };
    if turns.is_empty() {
        return Err("The agent returned no readable messages for this chat.".into());
    }
    Ok(turns)
}

pub async fn fork(agent: Agent, cwd: PathBuf, id: &str) -> Result<Option<String>, String> {
    if agent == Agent::Claude || agent.path().is_none() {
        return Ok(None);
    }
    timeout(Duration::from_secs(30), async {
        let mut probe = Probe::start(agent, cwd)?;
        let fork = probe.driver().fork_session(agent, id).await?;
        probe.close().await;
        Ok(fork)
    })
    .await
    .map_err(|_| "Forking the agent session timed out.".to_owned())?
}

impl Driver<'_> {
    async fn fork_session(&mut self, agent: Agent, id: &str) -> Result<Option<String>, String> {
        let fork = if agent == Agent::Codex {
            self.initialize_codex().await?;
            let reply = self
                .rpc(
                    2,
                    "thread/fork",
                    json!({
                        "threadId":id, "cwd":self.session.cwd, "excludeTurns":true
                    }),
                )
                .await?;
            string(&reply["thread"]["id"]).to_owned()
        } else {
            let init = self.initialize_acp().await?;
            if !init["agentCapabilities"]["sessionCapabilities"]["fork"].is_object() {
                return Ok(None);
            }
            let reply = self
                .rpc(
                    2,
                    "session/fork",
                    json!({
                        "sessionId":id, "cwd":self.session.cwd, "mcpServers":[]
                    }),
                )
                .await?;
            string(&reply["sessionId"]).to_owned()
        };
        if fork.trim().is_empty() || fork == id {
            return Err("The agent did not return a new session ID.".into());
        }
        Ok(Some(fork))
    }

    async fn list_sessions(&mut self, agent: Agent) -> Result<Vec<Summary>, String> {
        let codex = agent == Agent::Codex;
        let (method, key, mut params) = if codex {
            self.initialize_codex().await?;
            (
                "thread/list",
                "data",
                json!({"cwd":self.session.cwd,"sortKey":"updated_at","limit":100,
                "archived":false,"sourceKinds":["cli","vscode","appServer","exec","unknown"]}),
            )
        } else {
            let init = self.initialize_acp().await?;
            if init["agentCapabilities"]["sessionCapabilities"]["list"].is_null() {
                return Err("This CLI does not support listing chats.".into());
            }
            ("session/list", "sessions", json!({"cwd":self.session.cwd}))
        };
        let mut found = Vec::new();
        let mut cursors = HashSet::new();
        loop {
            let page = self
                .rpc(2 + cursors.len() as u64, method, params.clone())
                .await?;
            let rows = page[key].as_array().ok_or("Invalid session list.")?;
            found.extend(
                rows.iter()
                    .filter_map(|row| summary(row, &self.session.cwd, codex)),
            );
            let next = string(&page["nextCursor"]);
            if next.is_empty() || rows.is_empty() {
                break;
            }
            if !cursors.insert(next.to_owned()) {
                return Err("The agent repeated a page of chats.".into());
            }
            params["cursor"] = json!(next);
        }
        Ok(found)
    }

    async fn codex_history(&mut self, id: &str) -> Result<Vec<Turn>, String> {
        self.initialize_codex().await?;
        let read = self
            .rpc(
                2,
                "thread/read",
                json!({"threadId":id,"includeTurns":false}),
            )
            .await?;
        let thread = &read["thread"];
        if thread["id"] != id || !same_directory(string(&thread["cwd"]), &self.session.cwd) {
            return Err("This thread belongs to another folder.".into());
        }
        let mut turns = Vec::new();
        if thread["historyMode"] == "paginated" {
            let mut params = json!({"threadId":id,"sortDirection":"asc","itemsView":"full","deferImages":true,"limit":50});
            let mut seen = HashSet::new();
            loop {
                let page = self
                    .rpc(3 + seen.len() as u64, "thread/turns/list", params.clone())
                    .await?;
                if !page["data"].is_array() {
                    return Err("Invalid Codex conversation history.".into());
                }
                parse_codex(&page["data"], &mut turns);
                let cursor = string(&page["nextCursor"]);
                if cursor.is_empty() {
                    break;
                }
                if !seen.insert(cursor.to_owned()) {
                    return Err("Repeated history cursor.".into());
                }
                params["cursor"] = json!(cursor);
            }
        } else {
            let full = self
                .rpc(3, "thread/read", json!({"threadId":id,"includeTurns":true}))
                .await?;
            parse_codex(&full["thread"]["turns"], &mut turns);
        }
        Ok(turns)
    }

    async fn acp_history(&mut self, id: &str) -> Result<Vec<Turn>, String> {
        self.initialize_acp().await?;
        self.send(json!({"jsonrpc":"2.0","id":2,"method":"session/load",
            "params":{"sessionId":id,"cwd":self.session.cwd,"mcpServers":[]}}))
            .await?;
        let mut turns = Vec::new();
        loop {
            let frame = self.next().await?;
            if frame["id"] == 2 {
                result(&frame)?;
                return Ok(turns);
            }
            let params = &frame["params"];
            if frame["method"] == "session/update" && params["sessionId"] == id {
                acp_update(&mut turns, &params["update"]);
            }
        }
    }
}

fn new_turn(prompt: &str) -> Turn {
    Turn {
        id: Uuid::new_v4().to_string(),
        replaces: None,
        prompt: prompt.into(),
        badges: vec![],
        files: vec![],
        blocks: vec![],
        error: None,
        stopped: false,
    }
}

fn text_block(turn: &mut Turn, text: &str) {
    if !text.trim().is_empty() {
        turn.blocks.push(Block::Text {
            text: text.to_owned(),
        });
    }
}

fn tool(turn: &mut Turn, label: &str, detail: &Value) {
    turn.blocks.push(Block::Tool {
        text: label.chars().take(140).collect(),
        detail: display(detail).chars().take(4000).collect(),
    })
}

fn content_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.into();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn parse_codex(rows: &Value, turns: &mut Vec<Turn>) {
    for row in rows.as_array().into_iter().flatten() {
        let mut current = None;
        for item in row["items"].as_array().into_iter().flatten() {
            let kind = string(&item["type"]);
            if kind == "userMessage" {
                let mut prompt = content_text(&item["content"]);
                if prompt.is_empty() {
                    prompt = string(&item["text"]).into();
                }
                if prompt.is_empty() {
                    prompt = "[Attachment]".into();
                }
                turns.push(new_turn(&prompt));
                current = turns.last_mut();
                continue;
            }
            let Some(turn) = current.as_deref_mut() else {
                continue;
            };
            match kind {
                "agentMessage" | "plan" => text_block(turn, string(&item["text"])),
                "exitedReviewMode" => text_block(turn, string(&item["review"])),
                "commandExecution" => tool(turn, "Run command", &item["command"]),
                "fileChange" => tool(turn, "Edit files", &item["changes"]),
                "webSearch" => tool(turn, "Search the web", &json!(codex::search_detail(item))),
                "mcpToolCall" | "dynamicToolCall" => {
                    tool(turn, string(&item["tool"]), &item["arguments"])
                }
                _ => {}
            }
        }
        if let Some(turn) = current {
            turn.stopped = matches!(string(&row["status"]), "interrupted" | "cancelled");
            turn.error = row["error"]["message"].as_str().map(str::to_owned);
        }
    }
}

fn acp_update(turns: &mut Vec<Turn>, update: &Value) {
    let kind = string(&update["sessionUpdate"]);
    let text = string(&update["content"]["text"]);
    if kind == "user_message_chunk" {
        if let Some(last) = turns.last_mut().filter(|t| t.blocks.is_empty()) {
            last.prompt.push_str(text);
        } else {
            turns.push(new_turn(text));
        }
        return;
    }
    let Some(turn) = turns.last_mut() else { return };
    match kind {
        "agent_message_chunk" if !text.is_empty() => {
            if let Some(Block::Text { text: previous }) = turn.blocks.last_mut() {
                previous.push_str(text);
            } else {
                turn.blocks.push(Block::Text { text: text.into() });
            }
        }
        "tool_call" => tool(
            turn,
            update["title"].as_str().unwrap_or("Use tool"),
            &update["rawInput"],
        ),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::Output;
    use super::*;
    use crate::store::Session;
    use std::process::Stdio;
    use tauri::ipc::Channel;
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        process::Command,
        sync::mpsc,
    };

    #[tokio::test]
    async fn forks_use_new_thread_ids_and_respect_acp_capabilities() {
        let mut child = Command::new("sh")
            .arg("-ec")
            .arg(
                r#"
            read -r init
            echo '{"id":1,"result":{}}'
            read -r ready
            read -r fork
            case "$fork" in *thread/fork*'"threadId":"source"'*) ;; *) exit 1;; esac
            echo '{"id":2,"result":{"thread":{"id":"branch","sessionId":"source"}}}'
            read -r init
            echo '{"id":1,"result":{}}'
            read -r init
            case "$init" in *initialize*) ;; *) exit 1;; esac
            echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"fork":{}}}}}'
            read -r fork
            case "$fork" in *session/fork*'"sessionId":"source"'*) ;; *) exit 1;; esac
            echo '{"id":2,"result":{"sessionId":"copy"}}'
        "#,
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut session = Session {
            cwd: std::env::temp_dir(),
            remote_id: None,
            context: String::new(),
        };
        let mut output = Output {
            blocks: vec![],
            channel: Channel::new(|_| Ok(())),
        };
        let mut driver = Driver {
            stdin: child.stdin.take().unwrap(),
            lines: BufReader::new(child.stdout.take().unwrap()).lines(),
            answers: mpsc::channel(1).1,
            session: &mut session,
            output: &mut output,
            turn_id: None,
        };
        timeout(Duration::from_secs(4), async {
            let codex = driver.fork_session(Agent::Codex, "source").await.unwrap();
            assert_eq!(codex.as_deref(), Some("branch"));
            let unsupported = driver
                .fork_session(Agent::Antigravity, "source")
                .await
                .unwrap();
            assert!(unsupported.is_none());
            let acp = driver
                .fork_session(Agent::Opencode, "source")
                .await
                .unwrap();
            assert_eq!(acp.as_deref(), Some("copy"));
            assert!(child.wait().await.unwrap().success());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn acp_discovery_paginates_and_loads_only_the_requested_session() {
        let project = if cfg!(windows) { "C:/demo" } else { "/demo" };
        let mut child = Command::new("sh").arg("-ec").arg(r#"
            read -r init
            echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"list":{}}}}}'
            read -r first
            case "$first" in *session/list*'/demo'*) ;; *) exit 1;; esac
            echo '{"id":2,"result":{"sessions":[{"sessionId":"a","cwd":"/demo","title":"First"}],"nextCursor":"page-two"}}'
            read -r second
            case "$second" in *session/list*page-two*) ;; *) exit 1;; esac
            echo '{"id":3,"result":{"sessions":[{"sessionId":"b","cwd":"/demo","title":"Second"},{"sessionId":"c","cwd":"/elsewhere","title":"Wrong project"}]}}'
            read -r init
            echo '{"id":1,"result":{"agentCapabilities":{"loadSession":true}}}'
            read -r load
            case "$load" in *session/load*'"sessionId":"b"'*) ;; *) exit 1;; esac
            echo '{"method":"session/update","params":{"sessionId":"a","update":{"sessionUpdate":"user_message_chunk","content":{"text":"Ignore"}}}}'
            echo '{"method":"session/update","params":{"sessionId":"b","update":{"sessionUpdate":"user_message_chunk","content":{"text":"Question"}}}}'
            echo '{"method":"session/update","params":{"sessionId":"b","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Reply"}}}}'
            echo '{"id":2,"result":{}}'
        "#.replace("/demo", project)).stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let mut session = Session {
            cwd: project.into(),
            remote_id: None,
            context: String::new(),
        };
        let mut output = Output {
            blocks: vec![],
            channel: Channel::new(|_| Ok(())),
        };
        let mut driver = Driver {
            stdin: child.stdin.take().unwrap(),
            lines: BufReader::new(child.stdout.take().unwrap()).lines(),
            answers: mpsc::channel(1).1,
            session: &mut session,
            output: &mut output,
            turn_id: None,
        };
        timeout(Duration::from_secs(4), async {
            let sessions = driver.list_sessions(Agent::Antigravity).await.unwrap();
            assert_eq!(sessions.len(), 2);
            let turns = driver.acp_history(&sessions[1].id).await.unwrap();
            assert_eq!(turns.len(), 1);
            assert_eq!(turns[0].prompt, "Question");
            assert!(matches!(&turns[0].blocks[..],[Block::Text{text}] if text=="Reply"));
            assert!(child.wait().await.unwrap().success());
        })
        .await
        .unwrap();
    }

    #[test]
    fn list_filters_projects_and_child_threads() {
        let project = tempfile::tempdir().unwrap();
        let cwd = project.path();
        let row = json!({"id":"id-1","cwd":cwd,"preview":"Question\nmore","updatedAt":123});
        let listed = summary(&row, cwd, true).unwrap();
        assert_eq!(listed.title, "Question");
        assert!(summary(&row, Path::new("/other"), true).is_none());
        let mut child = row;
        child["parentThreadId"] = json!("parent");
        assert!(summary(&child, cwd, true).is_none());
        let acp = json!({"sessionId":"session","title":"Demo","updatedAt":"2026-01-01T00:00:00.123Z","cwd":cwd});
        assert_eq!(summary(&acp, cwd, false).unwrap().updated, 1767225600);
    }

    #[test]
    fn codex_history_preserves_user_and_tool_order() {
        let mut turns = vec![];
        parse_codex(
            &json!([{"items":[
            {"type":"userMessage","content":[{"type":"text","text":"Test"}]},
            {"type":"commandExecution","command":"ls"},
            {"type":"agentMessage","text":"Done"}
        ]},{"items":[{"type":"userMessage","text":"Next"}],"status":"interrupted"}]),
            &mut turns,
        );
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].prompt, "Test");
        assert!(matches!(&turns[0].blocks[0],Block::Tool{detail,..} if detail=="ls"));
        assert!(matches!(&turns[0].blocks[1],Block::Text{text} if text=="Done"));
        assert!(turns[1].stopped);
    }

    #[test]
    fn acp_replay_joins_chunks_without_including_thoughts() {
        let mut turns = vec![];
        for (kind, text) in [
            ("user_message_chunk", "Hi"),
            ("agent_thought_chunk", "hidden"),
            ("agent_message_chunk", "Hello "),
            ("agent_message_chunk", "there"),
            ("user_message_chunk", "Again"),
        ] {
            acp_update(
                &mut turns,
                &json!({"sessionUpdate":kind,"content":{"type":"text","text":text}}),
            );
        }
        assert_eq!(turns.len(), 2);
        assert!(matches!(&turns[0].blocks[..],[Block::Text{text}] if text=="Hello there"));
    }
}

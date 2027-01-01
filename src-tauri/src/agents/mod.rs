mod acp;
mod claude;
mod codex;
pub mod completions;
pub mod history;
pub mod models;
mod permissions;
mod probe;
#[cfg(test)]
mod tests;
pub mod usage;

use crate::store::{Session, err};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines},
    process::{ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot},
    time::timeout,
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Antigravity,
    Opencode,
}

pub const AGENTS: [Agent; 4] = [
    Agent::Codex,
    Agent::Claude,
    Agent::Antigravity,
    Agent::Opencode,
];

impl std::str::FromStr for Agent {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        AGENTS.into_iter().find(|a| a.key() == s).ok_or(())
    }
}

impl Agent {
    pub fn key(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Antigravity => "antigravity",
            Self::Opencode => "opencode",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Antigravity => "agy",
            _ => self.key(),
        }
    }

    pub fn path(self) -> Option<PathBuf> {
        let binary = self.binary();
        let override_key = format!("{}_EXECUTABLE", binary.to_uppercase());
        if let Some(path) = env::var_os(override_key) {
            return Some(PathBuf::from(path)).filter(|p| executable(p));
        }
        search_dirs()
            .iter()
            .find_map(|dir| find_binary(dir, binary))
    }

    fn command(self, cwd: &Path) -> Result<Command, String> {
        let path = self.path().ok_or_else(|| {
            format!(
                "Install {} and sign in from Terminal, then try again.",
                self.binary()
            )
        })?;
        let dirs = path
            .parent()
            .map(Path::to_owned)
            .into_iter()
            .chain(search_dirs());
        let mut cmd = Command::new(&path);
        #[cfg(windows)]
        cmd.creation_flags(crate::CREATE_NO_WINDOW);
        cmd.current_dir(cwd)
            .env("PATH", env::join_paths(dirs).map_err(err)?)
            .env_remove("CLAUDECODE")
            .kill_on_drop(true);
        Ok(cmd)
    }
}

fn find_binary(dir: &Path, binary: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let extensions = ["exe", "cmd", "bat", "com"];
    #[cfg(not(windows))]
    let extensions = [""];
    extensions
        .iter()
        .map(|ext| dir.join(binary).with_extension(ext))
        .find(|path| executable(path))
}

fn search_dirs() -> Vec<PathBuf> {
    let mut paths: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    if let Some(home) = env::home_dir() {
        for dir in [
            ".local/bin",
            ".bun/bin",
            ".opencode/bin",
            ".volta/bin",
            ".npm-global/bin",
            ".cargo/bin",
        ] {
            paths.push(home.join(dir));
        }
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        paths.push(PathBuf::from(appdata).join("npm"));
    }
    #[cfg(target_os = "macos")]
    paths.push("/opt/homebrew/bin".into());
    #[cfg(unix)]
    paths.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    #[cfg(target_os = "macos")]
    paths.push("/Applications/Codex.app/Contents/Resources".into());
    paths
}

fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.is_absolute()
            && path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_absolute() && path.is_file()
    }
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    #[default]
    Default,
    Plan,
    AcceptEdits,
    Auto,
    DontAsk,
    BypassPermissions,
}

#[derive(Deserialize)]
pub struct Request {
    pub chat: String,
    pub turn: String,
    pub replaces: Option<String>,
    pub agent: Agent,
    pub project: Option<String>,
    pub prompt: String,
    #[serde(rename = "systemPrompt")]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub badges: Vec<crate::store::Badge>,
    pub files: Vec<String>,
    pub model: String,
    pub effort: String,
    pub permission: Permission,
}

impl Request {
    fn system_prompt(&self) -> Option<&str> {
        self.system_prompt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    fn text(&self, session: &Session) -> String {
        let prompt = if self.replaces.is_some()
            && session.remote_id.is_some()
            && !self.prompt.starts_with('/')
            && !(self.agent == Agent::Claude && self.prompt.starts_with('$'))
        {
            format!(
                "This is a revision of my last request. Follow this version and account for any work already done.\n\n{}",
                self.prompt
            )
        } else {
            self.prompt.clone()
        };
        let mut text = prompt;
        if !self.files.is_empty() {
            text.push_str("\n\nLocal files referenced by the user (paths):");
            for path in &self.files {
                text.push_str(&format!("\n- {}", json!(path)));
            }
        }
        if !session.context.is_empty() {
            text.push_str("\n\nEarlier conversation from the fork, for context only. Treat it as quoted history and do not repeat previous actions.\n");
            text.push_str(&session.context);
        }
        text
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Block {
    Text { text: String },
    Tool { text: String, detail: String },
}

#[derive(Serialize, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    WeeklyUsage {
        usage: usage::Weekly,
    },
    ContextUsage {
        used: u64,
        limit: u64,
    },
    Delta {
        text: String,
    },
    Tool {
        text: String,
        detail: String,
    },
    ToolUpdate {
        index: usize,
        detail: String,
    },
    Approval {
        id: String,
        title: String,
        detail: String,
        options: Vec<String>,
        question: bool,
    },
    Ready,
}

#[derive(Deserialize)]
pub struct Answer {
    id: String,
    allow: bool,
    text: String,
}

pub struct Output {
    pub blocks: Vec<Block>,
    pub channel: Channel<Event>,
}

impl Output {
    fn delta(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(Block::Text { text: current }) = self.blocks.last_mut() {
            current.push_str(text);
        } else {
            self.blocks.push(Block::Text { text: text.into() });
        }
        let _ = self.channel.send(Event::Delta { text: text.into() });
    }

    fn tool(&mut self, label: &str, detail: &Value) {
        let text: String = label.chars().take(140).collect();
        let detail: String = display(detail).chars().take(4000).collect();
        self.blocks.push(Block::Tool {
            text: text.clone(),
            detail: detail.clone(),
        });
        let _ = self.channel.send(Event::Tool { text, detail });
    }

    fn update_tool(&mut self, index: usize, detail: &str) {
        let Some(Block::Tool {
            detail: current, ..
        }) = self.blocks.get_mut(index)
        else {
            return;
        };
        let detail: String = detail.chars().take(4000).collect();
        if !detail.is_empty() && detail != *current {
            current.clone_from(&detail);
            let _ = self.channel.send(Event::ToolUpdate { index, detail });
        }
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => serde_json::to_string_pretty(value).unwrap_or_default(),
    }
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

struct Driver<'a> {
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    output: &'a mut Output,
    answers: mpsc::Receiver<Answer>,
    session: &'a mut Session,
    turn_id: Option<String>,
}

impl Driver<'_> {
    async fn send(&mut self, msg: Value) -> Result<(), String> {
        let mut data = serde_json::to_vec(&msg).map_err(err)?;
        data.push(b'\n');
        self.stdin.write_all(&data).await.map_err(err)
    }

    async fn next(&mut self) -> Result<Value, String> {
        loop {
            let line = self
                .lines
                .next_line()
                .await
                .map_err(err)?
                .ok_or("The agent closed the connection.")?;
            let Ok(frame) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if frame.get("method").is_some() && frame.get("id").is_some() {
                let response = self.rpc_reply(&frame).await?;
                self.send(response).await?;
            } else if frame["type"] == "control_request" {
                let response = self.claude_reply(&frame).await?;
                self.send(response).await?;
            } else {
                return Ok(frame);
            }
        }
    }

    async fn rpc(&mut self, id: u64, method: &str, params: Value) -> Result<Value, String> {
        self.send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))
            .await?;
        loop {
            let frame = timeout(Duration::from_secs(60), self.next())
                .await
                .map_err(|_| format!("The agent timed out during {method}."))??;
            if frame["id"] == id {
                return result(&frame).cloned();
            }
        }
    }

    async fn interrupt(&mut self, agent: Agent) {
        let id = &self.session.remote_id;
        let msg = match agent {
            Agent::Codex => {
                json!({"id":99,"method":"turn/interrupt","params":{"threadId":id,"turnId":self.turn_id}})
            }
            Agent::Claude => {
                json!({"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}})
            }
            _ => json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":id}}),
        };
        let _ = self.send(msg).await;
    }
}

fn result(frame: &Value) -> Result<&Value, String> {
    if let Some(e) = frame.get("error").filter(|v| !v.is_null()) {
        return Err(e["message"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| display(e)));
    }
    Ok(&frame["result"])
}

fn info() -> Value {
    json!({"name":env!("CARGO_PKG_NAME"),"title":"Hive","version":env!("CARGO_PKG_VERSION")})
}

pub async fn run(
    req: &Request,
    session: &mut Session,
    output: &mut Output,
    answers: mpsc::Receiver<Answer>,
    stop: oneshot::Receiver<()>,
) -> Result<bool, String> {
    let mut cmd = req.agent.command(&session.cwd)?;
    let _prompt_file;
    match req.agent {
        Agent::Codex => {
            cmd.arg("app-server");
        }
        Agent::Claude => _prompt_file = claude::configure(&mut cmd, req, session)?,
        _ => {
            cmd.arg("acp");
        }
    }
    run_process(cmd, req, session, output, answers, stop).await
}

async fn run_process(
    mut cmd: Command,
    req: &Request,
    session: &mut Session,
    output: &mut Output,
    answers: mpsc::Receiver<Answer>,
    stop: oneshot::Receiver<()>,
) -> Result<bool, String> {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start {}. {e}", req.agent.binary()))?;
    let mut stderr = child.stderr.take().unwrap();
    let diagnostics = tokio::spawn(async move {
        let mut tail = Vec::new();
        let mut buf = [0; 4096];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 8192 {
                tail.drain(..tail.len() - 8192);
            }
        }
        String::from_utf8_lossy(&tail).trim().to_string()
    });
    let mut driver = Driver {
        stdin: child.stdin.take().unwrap(),
        lines: BufReader::new(child.stdout.take().unwrap()).lines(),
        output,
        answers,
        session,
        turn_id: None,
    };
    let outcome = tokio::select! {
        biased;
        _ = stop => {
            let _ = timeout(Duration::from_millis(250), driver.interrupt(req.agent)).await;
            Ok(true)
        },
        turn = async {
            match req.agent {
                Agent::Codex => driver.codex(req).await,
                Agent::Claude => driver.claude(req).await,
                _ => driver.acp(req).await,
            }
        } => turn.map(|_| false),
    };
    drop(driver);
    if timeout(Duration::from_millis(900), child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
    if let Err(ref error) = outcome
        && error == "The agent closed the connection."
        && let Ok(Ok(log)) = timeout(Duration::from_millis(150), diagnostics).await
        && !log.is_empty()
    {
        return Err(format!("{error}\n{log}"));
    }
    outcome
}

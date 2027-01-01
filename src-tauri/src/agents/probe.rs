use super::{Agent, Driver, Output, Session, Value, err, json, string};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Child,
    sync::mpsc,
    time::timeout,
};

pub(super) struct Probe {
    child: Child,
    session: Session,
    output: Output,
}

impl Probe {
    pub fn start(agent: Agent, cwd: PathBuf) -> Result<Self, String> {
        let mut cmd = agent.command(&cwd)?;
        match agent {
            Agent::Codex => cmd.arg("app-server"),
            Agent::Claude => cmd.args([
                "--print",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
            ]),
            _ => cmd.arg("acp"),
        };
        let child = cmd
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(err)?;
        Ok(Self {
            child,
            session: Session {
                cwd,
                remote_id: None,
                context: String::new(),
            },
            output: Output {
                blocks: vec![],
                channel: Channel::new(|_| Ok(())),
            },
        })
    }

    pub fn driver(&mut self) -> Driver<'_> {
        Driver {
            stdin: self.child.stdin.take().unwrap(),
            lines: BufReader::new(self.child.stdout.take().unwrap()).lines(),
            answers: mpsc::channel(1).1,
            output: &mut self.output,
            session: &mut self.session,
            turn_id: None,
        }
    }

    pub async fn close(mut self) {
        let _ = timeout(Duration::from_millis(500), self.child.wait()).await;
    }
}

impl Driver<'_> {
    pub(super) async fn claude_catalog(&mut self) -> Result<Value, String> {
        self.claude_control("init", "initialize").await
    }

    pub(super) async fn claude_control(
        &mut self,
        id: &str,
        subtype: &str,
    ) -> Result<Value, String> {
        self.send(json!({"type":"control_request","request_id":id,"request":{"subtype":subtype}}))
            .await?;
        loop {
            let mut frame = self.next().await?;
            let reply = &mut frame["response"];
            if reply["request_id"] != id {
                continue;
            }
            if reply["subtype"] == "error" {
                return Err(string(&reply["error"]).into());
            }
            return Ok(reply["response"].take());
        }
    }
}

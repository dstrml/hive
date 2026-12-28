use super::{Agent, Driver, Value, err, json, probe::Probe, result, string};
use serde::Serialize;
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::timeout;

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Command,
    Skill,
    SlashSkill,
}

#[derive(Serialize, Debug)]
pub struct Entry {
    pub(super) name: String,
    description: String,
    hint: String,
    pub(super) kind: Kind,
    #[serde(skip)]
    pub(super) path: Option<String>,
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

fn description(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(280)
        .collect()
}

fn commands(rows: &Value, claude: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    for row in rows.as_array().into_iter().flatten() {
        let name = string(&row["name"]).trim().trim_start_matches('/');
        if !valid_name(name) || name.starts_with("__") {
            continue;
        }
        let source = string(&row["source"]);
        let skill = row["isSkill"] == true
            || matches!(source, "skill" | "project" | "user" | "plugin" | "managed");
        if claude
            && !skill
            && matches!(
                name,
                "clear"
                    | "usage"
                    | "config"
                    | "model"
                    | "agents"
                    | "color"
                    | "output-style"
                    | "effort"
                    | "fast"
                    | "focus"
                    | "heapdump"
                    | "mcp"
                    | "rename"
                    | "reload-plugins"
                    | "reload-skills"
                    | "recap"
                    | "workflow-launch-exec"
                    | "list-agents"
                    | "auto-mode-setup"
                    | "doctor"
            )
        {
            continue;
        }
        let hint = row["argumentHint"]
            .as_str()
            .unwrap_or_else(|| string(&row["input"]["hint"]));
        entries.push(Entry {
            name: name.into(),
            description: description(string(&row["description"])),
            hint: hint.trim().into(),
            kind: if skill {
                Kind::SlashSkill
            } else {
                Kind::Command
            },
            path: None,
        });
    }
    entries
}

fn codex_skills(catalog: &Value) -> Vec<Entry> {
    catalog["data"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| group["skills"].as_array().into_iter().flatten())
        .filter_map(|row| {
            let name = string(&row["name"]);
            let path = string(&row["path"]);
            if row["enabled"] == false || !valid_name(name) || path.is_empty() {
                return None;
            }
            let short = string(&row["interface"]["shortDescription"]);
            Some(Entry {
                name: name.into(),
                description: description(if short.is_empty() {
                    string(&row["description"])
                } else {
                    short
                }),
                kind: Kind::Skill,
                path: Some(path.into()),
                hint: String::new(),
            })
        })
        .collect()
}

pub(super) fn mentions(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let prose = text.split("```").step_by(2);
    for word in prose.flat_map(|part| {
        part.split(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '>'))
    }) {
        let Some(token) = word.strip_prefix('$') else {
            continue;
        };
        let name = token.trim_end_matches(['.', ',', ':', ')', ']', '}', '!', '?', ';']);
        if valid_name(name) && !name.starts_with(char::is_numeric) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub(super) fn with_skills(mut text: String, refs: &[&str], entries: &[Entry]) -> String {
    let mut requested = Vec::new();
    for name in refs {
        let Some(entry) = entries
            .iter()
            .find(|e| e.name == *name && e.kind != Kind::Command)
        else {
            continue;
        };
        if entry.kind == Kind::SlashSkill
            && text
                .strip_prefix('$')
                .and_then(|s| s.split_whitespace().next())
                == Some(name)
        {
            text.replace_range(..1, "/");
        } else {
            requested.push(format!("`{name}`"));
        }
    }
    if !requested.is_empty() {
        text.push_str("\n\nUse the following skills for this request: ");
        text.push_str(&requested.join(", "));
    }
    text
}

fn skill_directories(agent: Agent, cwd: &Path) -> Vec<PathBuf> {
    let local: &[&str] = match agent {
        Agent::Opencode => &[".opencode/skills", ".agents/skills", ".claude/skills"],
        Agent::Antigravity => &[".agents/skills", ".agent/skills", ".gemini/skills"],
        _ => return vec![],
    };
    let mut dirs = Vec::new();
    for root in cwd.ancestors() {
        dirs.extend(local.iter().map(|p| root.join(p)));
        if root.join(".git").exists() {
            break;
        }
    }
    if let Some(home) = env::home_dir() {
        dirs.push(home.join(".agents/skills"));
        if agent == Agent::Opencode {
            dirs.push(home.join(".claude/skills"));
            let config = env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            dirs.push(config.join("opencode/skills"));
        } else {
            dirs.push(home.join(".gemini/antigravity/skills"));
            dirs.push(home.join(".gemini/antigravity-cli/skills"));
        }
    }
    dirs
}

pub(super) async fn local_skills(agent: Agent, cwd: &Path) -> Result<Vec<Entry>, String> {
    if !matches!(agent, Agent::Opencode | Agent::Antigravity) {
        return Ok(vec![]);
    }
    let cwd = cwd.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        for dir in skill_directories(agent, &cwd) {
            let Ok(children) = fs::read_dir(dir) else {
                continue;
            };
            for child in children.flatten() {
                let name = child.file_name().to_string_lossy().into_owned();
                let path = child.path().join("SKILL.md");
                if !valid_name(&name)
                    || name.starts_with('.')
                    || !path.is_file()
                    || !seen.insert(name.clone())
                {
                    continue;
                }
                let mut header = String::new();
                if let Ok(file) = fs::File::open(path) {
                    let _ = file.take(4096).read_to_string(&mut header);
                }
                let mut lines = header.lines();
                let detail = if lines.next().map(str::trim) == Some("---") {
                    lines
                        .take_while(|line| line.trim() != "---")
                        .find_map(|line| line.strip_prefix("description:"))
                        .unwrap_or("")
                        .trim()
                        .trim_matches(['\'', '"'])
                } else {
                    ""
                };
                entries.push(Entry {
                    name,
                    description: description(detail),
                    hint: String::new(),
                    kind: Kind::Skill,
                    path: None,
                });
            }
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    })
    .await
    .map_err(err)
}

impl Driver<'_> {
    pub(super) async fn list_codex_skills(&mut self) -> Result<Vec<Entry>, String> {
        let data = self
            .rpc(
                5,
                "skills/list",
                json!({"cwds":[self.session.cwd], "forceReload":true}),
            )
            .await?;
        Ok(codex_skills(&data))
    }

    pub(super) async fn list_claude_commands(&mut self) -> Result<Vec<Entry>, String> {
        let catalog = self.claude_catalog().await?;
        Ok(commands(&catalog["commands"], true))
    }

    async fn acp_commands(&mut self) -> Result<Vec<Entry>, String> {
        let init = self.initialize_acp().await?;
        let capabilities = &init["agentCapabilities"]["sessionCapabilities"];
        self.send(json!({
            "jsonrpc":"2.0","id":2,"method":"session/new",
            "params":{"cwd":self.session.cwd,"mcpServers":[]}
        }))
        .await?;
        let mut early = Vec::new();
        let probe_id = loop {
            let frame = self.next().await?;
            if frame["id"] == 2 {
                break result(&frame)?["sessionId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Missing command lookup session ID.")?
                    .to_owned();
            }
            if let Some(update) = command_update(&frame) {
                early.push(update);
            }
        };
        let listed = timeout(Duration::from_millis(1500), async {
            if let Some((_, entries)) = early.into_iter().rev().find(|(id, _)| id == &probe_id) {
                return entries;
            }
            while let Ok(frame) = self.next().await {
                if let Some((id, entries)) = command_update(&frame)
                    && id == probe_id
                {
                    return entries;
                }
            }
            vec![]
        })
        .await
        .unwrap_or_default();
        let cleanup = if capabilities["delete"].is_object() {
            "session/delete"
        } else if capabilities["close"].is_object() {
            "session/close"
        } else {
            return Ok(listed);
        };
        let _ = timeout(
            Duration::from_secs(2),
            self.rpc(3, cleanup, json!({"sessionId":probe_id})),
        )
        .await;
        Ok(listed)
    }
}

fn command_update(frame: &Value) -> Option<(String, Vec<Entry>)> {
    let params = &frame["params"];
    if frame["method"] != "session/update"
        || params["update"]["sessionUpdate"] != "available_commands_update"
    {
        return None;
    }
    Some((
        params["sessionId"].as_str()?.into(),
        commands(&params["update"]["availableCommands"], false),
    ))
}

async fn discover(agent: Agent, cwd: PathBuf) -> Result<Vec<Entry>, String> {
    let mut probe = Probe::start(agent, cwd)?;
    let mut driver = probe.driver();
    let entries = match agent {
        Agent::Codex => {
            driver.initialize_codex().await?;
            driver.list_codex_skills().await?
        }
        Agent::Claude => driver.list_claude_commands().await?,
        _ => driver.acp_commands().await?,
    };
    drop(driver);
    probe.close().await;
    Ok(entries)
}

pub async fn list(agent: Agent, cwd: PathBuf, skills_only: bool) -> Result<Vec<Entry>, String> {
    let local = local_skills(agent, &cwd).await?;
    if skills_only && matches!(agent, Agent::Opencode | Agent::Antigravity) {
        return Ok(local);
    }
    let remote = timeout(Duration::from_secs(12), discover(agent, cwd))
        .await
        .map_err(|_| "Command lookup timed out.".to_string())
        .and_then(|r| r);
    let mut entries = match remote {
        Ok(result) => result,
        Err(e) if local.is_empty() => return Err(e),
        Err(_) => vec![],
    };
    for skill in local {
        if let Some(command) = entries.iter_mut().find(|cmd| cmd.name == skill.name) {
            command.kind = Kind::SlashSkill;
        } else {
            entries.push(skill);
        }
    }
    let mut names = HashSet::new();
    entries.retain(|e| names.insert(e.name.clone()));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_lists_only_usable_skills() {
        let skills = codex_skills(&json!({"data":[{"skills":[
            {"name":"doc","description":"Long description","interface":{"shortDescription":"Write docs"},"path":"/a/SKILL.md"},
            {"name":"disabled","enabled":false,"path":"/b/SKILL.md"},
            {"name":"no-path"},
            {"name":"two words","path":"/c/SKILL.md"}
        ]}]}));
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name, "doc");
        assert_eq!(skills[0].description, "Write docs");
        assert_eq!(skills[0].path.as_deref(), Some("/a/SKILL.md"));
    }

    #[test]
    fn mentions_follow_the_current_prompt_and_ignore_code_and_prices() {
        assert_eq!(
            mentions("($a) $b:c. $a $5.20 `$test` ```sh\n$example\n```"),
            ["a", "b:c"]
        );
        assert!(mentions("removed the skill").is_empty());
    }

    #[test]
    fn claude_keeps_user_commands_and_maps_known_skills_only() {
        let commands = commands(
            &json!([
                {"name":"model"},
                {"name":"model","source":"user"},
                {"name":"tools:format","source":"plugin","argumentHint":"[file]"},
                {"name":"review"}
            ]),
            true,
        );
        assert_eq!(commands.len(), 3);
        assert_eq!(commands[1].hint, "[file]");
        let prompt = "$tools:format x.rs";
        assert_eq!(
            with_skills(prompt.into(), &mentions(prompt), &commands),
            "/tools:format x.rs"
        );
        let prompt = "Please use $tools:format and explain $PATH";
        let result = with_skills(prompt.into(), &mentions(prompt), &commands);
        assert!(result.ends_with("`tools:format`"));
        assert_eq!(with_skills("$PATH".into(), &["PATH"], &commands), "$PATH");
    }

    #[test]
    fn acp_reads_command_argument_hints() {
        let items = commands(
            &json!([{"name":"/init","description":"Initialize","input":{"hint":"directory"}}]),
            false,
        );
        assert_eq!(items[0].name, "init");
        assert_eq!(items[0].hint, "directory");
    }

    #[tokio::test]
    async fn acp_discovery_uses_and_cleans_up_only_its_temporary_session() {
        use super::super::Output;
        use crate::store::Session;
        use std::process::Stdio;
        use tauri::ipc::Channel;
        use tokio::{
            io::{AsyncBufReadExt, BufReader},
            process::Command,
            sync::mpsc,
        };
        let mut child = Command::new("sh").arg("-ec").arg(r#"
            read -r init
            echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"delete":{}}}}}'
            read -r open
            echo '{"method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"wrong"}]}}}'
            echo '{"method":"session/update","params":{"sessionId":"temporary","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"demo"}]}}}'
            echo '{"id":2,"result":{"sessionId":"temporary"}}'
            read -r cleanup
            case "$cleanup" in *session/delete*'"sessionId":"temporary"'*) ;; *) exit 1;; esac
            echo '{"id":3,"result":{}}'
        "#).stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let mut session = Session {
            cwd: env::temp_dir(),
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
            session: &mut session,
            output: &mut output,
            answers: mpsc::channel(1).1,
            turn_id: None,
        };
        let result = timeout(Duration::from_secs(4), driver.acp_commands())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result[0].name, "demo");
        drop(driver);
        assert!(child.wait().await.unwrap().success());
    }
}

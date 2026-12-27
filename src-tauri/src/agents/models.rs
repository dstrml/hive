use super::{Agent, Value, err, json, probe::Probe, string};
use serde::Serialize;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::time::timeout;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    id: String,
    name: String,
    is_default: bool,
    efforts: Option<Vec<String>>,
    default_effort: Option<String>,
}

fn effort_levels(row: &Value) -> Option<Vec<String>> {
    if row["supportsEffort"] == false {
        return Some(vec![]);
    }
    let levels = row["supportedReasoningEfforts"]
        .as_array()
        .or_else(|| row["supportedEffortLevels"].as_array())?;
    Some(
        levels
            .iter()
            .filter_map(|level| level["reasoningEffort"].as_str().or_else(|| level.as_str()))
            .map(str::to_owned)
            .collect(),
    )
}

fn add(models: &mut Vec<Model>, id: &str, name: &str, row: &Value) {
    let id = id.trim();
    if id.is_empty() || id == "default" {
        return;
    }
    let default_alias = row["value"] == "default";
    let is_default = default_alias || row["isDefault"] == true;
    let name = if default_alias || name.trim().is_empty() {
        id
    } else {
        name.trim()
    };
    if let Some(existing) = models.iter_mut().find(|m| m.id == id) {
        existing.is_default |= is_default;
        if existing.name == id && name != id {
            existing.name = name.to_owned();
        }
        return;
    }
    models.push(Model {
        id: id.to_owned(),
        name: name.to_owned(),
        is_default,
        efforts: effort_levels(row),
        default_effort: row["defaultReasoningEffort"].as_str().map(str::to_owned),
    });
}

fn parse_lines(agent: Agent, text: &str) -> Vec<Model> {
    let mut models = Vec::new();
    for line in text.lines().map(str::trim) {
        if agent == Agent::Opencode && line.contains('/') && !line.contains(char::is_whitespace) {
            add(&mut models, line, line, &Value::Null);
        } else if let Some((id, name)) = line.split_once('\t') {
            add(&mut models, id, name, &Value::Null);
        }
    }
    models
}

pub async fn list(agent: Agent, cwd: PathBuf) -> Result<Vec<Model>, String> {
    std::fs::create_dir_all(&cwd).map_err(err)?;
    timeout(Duration::from_secs(15), discover(agent, cwd))
        .await
        .map_err(|_| "Model lookup timed out.".to_owned())?
}

async fn discover(agent: Agent, cwd: PathBuf) -> Result<Vec<Model>, String> {
    if matches!(agent, Agent::Antigravity | Agent::Opencode) {
        let mut cmd = agent.command(&cwd)?;
        cmd.stderr(Stdio::null()).env("NO_COLOR", "1").arg("models");
        if agent == Agent::Opencode {
            cmd.arg("--standalone");
        }
        let output = cmd.stdin(Stdio::null()).output().await.map_err(err)?;
        return Ok(parse_lines(agent, &String::from_utf8_lossy(&output.stdout)));
    }
    let mut probe = Probe::start(agent, cwd)?;
    let mut driver = probe.driver();
    let mut models = Vec::new();
    if agent == Agent::Codex {
        driver.initialize_codex().await?;
        let mut cursor = Value::Null;
        for id in 2..12 {
            let page = driver
                .rpc(
                    id,
                    "model/list",
                    json!({"limit":50,"includeHidden":false,"cursor":cursor}),
                )
                .await?;
            for row in page["data"].as_array().into_iter().flatten() {
                let key = row["model"].as_str().unwrap_or_else(|| string(&row["id"]));
                add(&mut models, key, string(&row["displayName"]), row);
            }
            if string(&page["nextCursor"]).is_empty() || cursor == page["nextCursor"] {
                break;
            }
            cursor = page["nextCursor"].clone();
        }
    } else {
        let catalog = driver.claude_catalog().await?;
        for row in catalog["models"].as_array().into_iter().flatten() {
            let id = row["resolvedModel"]
                .as_str()
                .unwrap_or_else(|| string(&row["value"]));
            add(&mut models, id, string(&row["displayName"]), row);
        }
    }
    drop(driver);
    probe.close().await;
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_default_alias_keeps_the_explicit_model_name_in_either_order() {
        let alias = json!({"value":"default","displayName":"Default (recommended)"});
        let opus = json!({"value":"opus","displayName":"Opus 5.6"});
        for rows in [[&alias, &opus], [&opus, &alias]] {
            let mut models = Vec::new();
            for row in rows {
                add(
                    &mut models,
                    "claude-opus-5-6",
                    string(&row["displayName"]),
                    row,
                );
            }
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].name, "Opus 5.6");
            assert!(models[0].is_default);
        }
    }

    #[test]
    fn reads_reasoning_levels_from_both_cli_formats() {
        let codex = json!({"supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"xhigh"}]});
        let claude = json!({"supportedEffortLevels":["low","xhigh"]});
        for row in [codex, claude] {
            assert_eq!(effort_levels(&row).unwrap(), ["low", "xhigh"]);
        }
        assert!(
            effort_levels(&json!({"supportsEffort":false}))
                .unwrap()
                .is_empty()
        );
        assert!(effort_levels(&json!({})).is_none());
    }

    #[test]
    fn model_lists_keep_ids_and_display_names() {
        let agy = parse_lines(
            Agent::Antigravity,
            "a-b\tModel A (High)\na-b\tModel A (High)",
        );
        assert_eq!(agy.len(), 1);
        assert_eq!(agy[0].name, "Model A (High)");
        let oc = parse_lines(Agent::Opencode, "provider/model\nloading models");
        assert_eq!(oc.len(), 1);
        assert_eq!(oc[0].id, "provider/model");
    }
}

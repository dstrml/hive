use super::{
    Summary, Turn, Value, content_text, err, new_turn, same_directory, string, text_block, title,
    tool,
};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

fn project_dir(cwd: &Path) -> Result<PathBuf, String> {
    let config = env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude")))
        .ok_or("Claude's configuration directory is unavailable.")?;
    let slug: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Ok(config.join("projects").join(slug))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

fn prompt(row: &Value) -> Option<String> {
    if row["type"] != "user"
        || row["isMeta"] == true
        || row["isCompactSummary"] == true
        || row["isSidechain"] == true
    {
        return None;
    }
    let text = content_text(&row["message"]["content"]);
    let text = text.trim();
    let tag = |name: &str| {
        text.split_once(&format!("<{name}>"))?
            .1
            .split_once(&format!("</{name}>"))
            .map(|(v, _)| v.trim())
    };
    if let Some(command) = tag("command-name") {
        return Some(
            format!("{} {}", command, tag("command-args").unwrap_or_default())
                .trim()
                .into(),
        );
    }
    if let Some(input) = tag("bash-input") {
        return Some(format!("! {input}"));
    }
    if text.is_empty()
        || text.starts_with("[Request interrupted")
        || text.starts_with("<local-command-")
        || text.starts_with("<system-reminder>")
        || text.starts_with("<task-notification>")
    {
        return None;
    }
    Some(text.into())
}

fn session_title(path: &Path, cwd: &Path) -> Option<String> {
    const WINDOW: u64 = 65536;
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut sample = Vec::new();
    (&mut file).take(WINDOW).read_to_end(&mut sample).ok()?;
    if size > WINDOW {
        file.seek(SeekFrom::Start(WINDOW.max(size - WINDOW))).ok()?;
        if size > WINDOW * 2 {
            sample.push(b'\n');
        }
        file.read_to_end(&mut sample).ok()?;
    }
    let mut first = None;
    let mut custom = None;
    let mut generated = None;
    for line in sample.split(|byte| *byte == b'\n') {
        let Ok(row) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        match string(&row["type"]) {
            "user" if first.is_none() => {
                if let Some(text) = prompt(&row) {
                    if let Some(dir) = row["cwd"].as_str()
                        && !same_directory(dir, cwd)
                    {
                        return None;
                    }
                    first = Some(title(&text));
                }
            }
            "custom-title" => custom = row["customTitle"].as_str().map(title),
            "ai-title" => generated = row["aiTitle"].as_str().map(title),
            "summary" if generated.is_none() => generated = row["summary"].as_str().map(title),
            _ => {}
        }
    }
    let first = first?;
    Some(
        custom
            .filter(|s| !s.is_empty())
            .or(generated.filter(|s| !s.is_empty()))
            .unwrap_or(first),
    )
}

pub(super) fn list(cwd: &Path) -> Result<Vec<Summary>, String> {
    let dir = project_dir(cwd)?;
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(err(e)),
    };
    Ok(files
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?;
            if path.extension()? != "jsonl" || !valid_id(id) || !entry.file_type().ok()?.is_file() {
                return None;
            }
            let updated = entry
                .metadata()
                .ok()?
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs() as i64;
            Some(Summary {
                id: id.into(),
                title: session_title(&path, cwd)?,
                updated,
            })
        })
        .collect())
}

pub(super) fn load(cwd: &Path, id: &str) -> Result<Vec<Turn>, String> {
    if !valid_id(id) {
        return Err("Invalid Claude session ID.".into());
    }
    let path = project_dir(cwd)?.join(format!("{id}.jsonl"));
    if path.is_symlink() || !path.is_file() {
        return Err("This Claude chat is no longer available.".into());
    }
    parse(BufReader::new(File::open(path).map_err(err)?), cwd)
}

fn parse(reader: impl BufRead, cwd: &Path) -> Result<Vec<Turn>, String> {
    let mut records = Vec::new();
    let mut positions = HashMap::new();
    for line in reader.split(b'\n') {
        let Ok(row) = serde_json::from_slice::<Value>(&line.map_err(err)?) else {
            continue;
        };
        if row["isSidechain"] == true
            || !matches!(
                string(&row["type"]),
                "user" | "assistant" | "system" | "attachment" | "progress"
            )
        {
            continue;
        }
        if let Some(id) = row["uuid"].as_str() {
            positions.insert(id.to_owned(), records.len());
        }
        records.push(row);
    }
    let mut current = records.len().checked_sub(1);
    let mut branch = Vec::new();
    while let Some(i) = current {
        let row = &records[i];
        branch.push(row);
        current = match row["parentUuid"]
            .as_str()
            .or_else(|| row["logicalParentUuid"].as_str())
        {
            Some(parent) => positions.get(parent).copied().filter(|p| *p < i),
            None if row.get("parentUuid").is_none() => i.checked_sub(1),
            None => None,
        };
    }
    let mut turns = Vec::new();
    for row in branch.into_iter().rev() {
        if let Some(text) = prompt(row) {
            if turns.is_empty()
                && let Some(dir) = row["cwd"].as_str()
                && !same_directory(dir, cwd)
            {
                return Err("This Claude chat belongs to another folder.".into());
            }
            turns.push(new_turn(&text));
        } else if row["type"] == "assistant"
            && let Some(turn) = turns.last_mut()
        {
            let content = &row["message"]["content"];
            if let Some(text) = content.as_str() {
                text_block(turn, text);
            }
            for block in content.as_array().into_iter().flatten() {
                match string(&block["type"]) {
                    "text" => text_block(turn, string(&block["text"])),
                    "tool_use" => tool(turn, string(&block["name"]), &block["input"]),
                    _ => {}
                }
            }
        }
    }
    Ok(turns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn claude_title_and_active_branch_skip_internal_messages() {
        let cwd = tempfile::tempdir().unwrap();
        let records = [
            json!({"uuid":"u1","type":"user","cwd":cwd.path(),"message":{"content":"First"}}),
            json!({"uuid":"a1","type":"assistant","parentUuid":"u1","message":{"content":[{"type":"text","text":"Hello"}]}}),
            json!({"uuid":"u2","type":"user","parentUuid":"a1","message":{"content":"discarded branch"}}),
            json!({"uuid":"u3","type":"user","parentUuid":"a1","message":{"content":[{"type":"text","text":"Second"}]}}),
            json!({"uuid":"tool","type":"assistant","parentUuid":"u3","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"notes"}}]}}),
            json!({"uuid":"result","type":"user","parentUuid":"tool","message":{"content":[{"type":"tool_result","content":"data"}]}}),
            json!({"uuid":"a3","type":"assistant","parentUuid":"result","message":{"content":[{"type":"thinking","thinking":"hidden"},{"type":"text","text":"Finished"}]}}),
            json!({"uuid":"side","type":"user","isSidechain":true,"message":{"content":"side chain"}}),
            json!({"type":"custom-title","customTitle":"Renamed"}),
        ];
        let text = records
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let path = cwd.path().join("example.jsonl");
        fs::write(&path, &text).unwrap();
        assert_eq!(session_title(&path, cwd.path()).as_deref(), Some("Renamed"));
        assert!(session_title(&path, Path::new("/wrong")).is_none());
        assert!(!valid_id("../bad"));
        let turns = parse(text.as_bytes(), cwd.path()).unwrap();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].prompt, "Second");
        assert_eq!(turns[1].blocks.len(), 2);
        assert!(matches!(&turns[1].blocks[1],crate::agents::Block::Text{text} if text=="Finished"));
    }
}

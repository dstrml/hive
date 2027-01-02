mod forks;

use crate::agents::{Agent, Block, Request, history::Summary};
use pulldown_cmark::{Event, Options, Parser, TagEnd};
use rusqlite::{Connection, OptionalExtension, functions::FunctionFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf, Prefix},
    sync::Mutex,
};
use uuid::Uuid;

pub struct Store {
    db: Mutex<Connection>,
    root: PathBuf,
}

#[derive(Serialize)]
pub struct Chat {
    pub id: String,
    agent: Agent,
    project: Option<String>,
    title: String,
    pinned: bool,
    updated: i64,
    external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit: Option<SearchHit>,
}

#[derive(Serialize)]
struct SearchHit {
    turn: String,
    preview: String,
}

pub struct SavedSession {
    pub agent: Agent,
    pub project: String,
    pub remote_id: String,
}

#[derive(Serialize)]
pub struct Library {
    projects: Vec<String>,
    pub chats: Vec<Chat>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum BadgeKind {
    Command,
    Skill,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Badge {
    pub from: usize,
    pub to: usize,
    pub kind: BadgeKind,
}

#[derive(Serialize)]
pub struct Turn {
    pub id: String,
    pub replaces: Option<String>,
    pub prompt: String,
    pub badges: Vec<Badge>,
    pub files: Vec<String>,
    pub blocks: Vec<Block>,
    pub error: Option<String>,
    pub stopped: bool,
}

pub struct Session {
    pub cwd: PathBuf,
    pub remote_id: Option<String>,
    pub context: String,
}

fn is_local_path(source: &str) -> bool {
    match source.as_bytes() {
        [] => false,
        [b'/' | b'\\', b'/' | b'\\', ..] => {
            let path = Path::new(source);
            let Some(Component::Prefix(prefix)) = path.components().next() else {
                return false;
            };
            path.is_absolute() && matches!(prefix.kind(), Prefix::VerbatimDisk(_))
        }
        _ => true,
    }
}

fn message_text(markdown: &str) -> String {
    let mut text = String::new();
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Text(s) | Event::Code(s) | Event::InlineHtml(s) | Event::Html(s) => {
                text.push_str(&s)
            }
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Item
                | TagEnd::Heading(_)
                | TagEnd::TableCell
                | TagEnd::CodeBlock,
            ) => text.push('\n'),
            _ => {}
        }
    }
    text
}

fn excerpt(text: &str, query: &str) -> Option<String> {
    let folded = text.to_lowercase();
    let offset = folded.find(query)?;
    let start = folded[..offset].chars().count().saturating_sub(32);
    let mut preview = String::new();
    if start > 0 {
        preview.push('…');
    }
    preview.extend(
        text.chars()
            .skip(start)
            .take(120.max(query.chars().count() + 32)),
    );
    Some(preview)
}

fn suggested_title(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(36)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root).map_err(err)?;
        let db = Connection::open(root.join("workspace.sqlite3")).map_err(err)?;
        db.create_scalar_function(
            "message_text",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(message_text(ctx.get_raw(0).as_str().unwrap_or_default())),
        )
        .map_err(err)?;
        db.create_scalar_function(
            "excerpt",
            2,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let query = ctx.get::<String>(0)?;
                Ok(ctx
                    .get_raw(1)
                    .as_str()
                    .ok()
                    .and_then(|text| excerpt(text, &query)))
            },
        )
        .map_err(err)?;
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS projects (path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS chats (
               id TEXT PRIMARY KEY, agent TEXT NOT NULL, project TEXT REFERENCES projects(path),
               title TEXT NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, updated INTEGER NOT NULL,
               remote_id TEXT
             );
             CREATE TABLE IF NOT EXISTS turns (
               id TEXT PRIMARY KEY, chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
               prompt TEXT NOT NULL, files TEXT NOT NULL, blocks TEXT NOT NULL DEFAULT '[]',
               error TEXT, stopped INTEGER NOT NULL DEFAULT 1
             );
             CREATE INDEX IF NOT EXISTS turns_chat ON turns(chat);
             CREATE TEMP TABLE chat_search (turn TEXT PRIMARY KEY, body TEXT NOT NULL);
             CREATE TEMP TRIGGER refresh_search AFTER UPDATE OF blocks ON turns
               BEGIN DELETE FROM chat_search WHERE turn=old.id; END;
             CREATE TEMP TRIGGER remove_search AFTER DELETE ON turns
               BEGIN DELETE FROM chat_search WHERE turn=old.id; END;
             CREATE INDEX IF NOT EXISTS chat_session ON chats(project, agent, remote_id);
             CREATE TABLE IF NOT EXISTS agent_sessions (
               id TEXT PRIMARY KEY, project TEXT NOT NULL REFERENCES projects(path) ON DELETE CASCADE,
               agent TEXT NOT NULL, remote_id TEXT NOT NULL, title TEXT NOT NULL, updated INTEGER NOT NULL,
               hidden INTEGER NOT NULL DEFAULT 0, listed INTEGER NOT NULL DEFAULT 1,
               UNIQUE(project,agent,remote_id)
             );
             CREATE TEMP VIEW available_sessions AS
             SELECT s.* FROM agent_sessions s WHERE s.hidden=0 AND NOT EXISTS (
               SELECT 1 FROM chats c WHERE c.project=s.project AND c.agent=s.agent AND c.remote_id=s.remote_id
             );",
        )
        .map_err(err)?;
        let version = db
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .map_err(err)?;
        if version == 0 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE turns ADD COLUMN badges TEXT NOT NULL DEFAULT '[]';
                 PRAGMA user_version = 1;
                 COMMIT;",
            )
            .map_err(err)?;
        }
        if version < 2 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE turns ADD COLUMN replaces TEXT;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )
            .map_err(err)?;
        }
        if version < 3 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE chats ADD COLUMN fork_root TEXT;
                 PRAGMA user_version = 3;
                 COMMIT;",
            )
            .map_err(err)?;
        }
        Ok(Self {
            db: Mutex::new(db),
            root,
        })
    }

    pub fn library(&self, query: &str) -> Result<Library, String> {
        let db = self.db.lock().map_err(err)?;
        let projects = if query.is_empty() {
            db.prepare("SELECT path FROM projects ORDER BY rowid DESC")
                .map_err(err)?
                .query_map([], |row| row.get(0))
                .map_err(err)?
                .collect::<Result<_, _>>()
                .map_err(err)?
        } else {
            db.execute_batch(
                "INSERT INTO chat_search(turn, body)
                 SELECT id, coalesce((
                   SELECT group_concat(CASE value->>'kind' WHEN 'text' THEN message_text(value->>'text')
                                            ELSE value->>'detail' END, char(10))
                   FROM json_each(blocks)
                 ), '') FROM turns WHERE id NOT IN (SELECT turn FROM chat_search)",
            ).map_err(err)?;
            Vec::new()
        };
        let mut stmt = db
            .prepare(
                "WITH results AS MATERIALIZED (
                   SELECT id, agent, project, title, pinned, updated, 0 AS external,
                     CASE WHEN ?1 != '' THEN (
                       SELECT json_array(id, snippet) FROM (
                         SELECT id, coalesce(excerpt(?1,prompt), excerpt(?1,body), excerpt(?1,error)) AS snippet
                         FROM turns JOIN chat_search ON turn=turns.id
                         WHERE chat = chats.id ORDER BY turns.rowid DESC
                       ) WHERE snippet IS NOT NULL LIMIT 1
                     ) END AS hit
                   FROM chats
                   UNION ALL
                   SELECT id,agent,project,title,0,updated,1,NULL FROM available_sessions
                 )
                 SELECT id,agent,project,title,pinned,updated,external,hit->>0,hit->>1 FROM results
                 WHERE ?1 = '' OR hit IS NOT NULL OR excerpt(?1,title) IS NOT NULL
                 ORDER BY pinned DESC, updated DESC, id DESC",
            )
            .map_err(err)?;
        let chats = stmt
            .query_map([query.to_lowercase()], |row| {
                Ok(Chat {
                    id: row.get(0)?,
                    agent: row
                        .get::<_, String>(1)?
                        .parse()
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    project: row.get(2)?,
                    title: row.get(3)?,
                    pinned: row.get(4)?,
                    updated: row.get(5)?,
                    external: row.get(6)?,
                    hit: match row.get(7)? {
                        Some(turn) => Some(SearchHit {
                            turn,
                            preview: row.get(8)?,
                        }),
                        None => None,
                    },
                })
            })
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        Ok(Library { projects, chats })
    }

    pub fn index_sessions(
        &self,
        project: &str,
        agent: Agent,
        sessions: Vec<Summary>,
    ) -> Result<(), String> {
        let mut db = self.db.lock().map_err(err)?;
        let tx = db.transaction().map_err(err)?;
        tx.execute(
            "UPDATE agent_sessions SET listed=0 WHERE project=? AND agent=? AND hidden=0",
            params![project, agent.key()],
        )
        .map_err(err)?;
        {
            let mut add = tx.prepare(
                "INSERT INTO agent_sessions(id,project,agent,remote_id,title,updated) VALUES(?,?,?,?,?,?)
                 ON CONFLICT(project,agent,remote_id) DO UPDATE
                 SET title=excluded.title, updated=excluded.updated, listed=1 WHERE hidden=0"
            ).map_err(err)?;
            for row in sessions {
                add.execute(params![
                    Uuid::new_v4().to_string(),
                    project,
                    agent.key(),
                    row.id,
                    row.title,
                    row.updated
                ])
                .map_err(err)?;
            }
        }
        tx.execute(
            "DELETE FROM agent_sessions WHERE project=? AND agent=? AND listed=0 AND hidden=0",
            params![project, agent.key()],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }

    pub fn pending(&self, chat: &str) -> Result<Option<SavedSession>, String> {
        self.db
            .lock()
            .map_err(err)?
            .query_row(
                "SELECT agent,project,remote_id FROM available_sessions WHERE id=?",
                [chat],
                |row| {
                    Ok(SavedSession {
                        agent: row
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                        project: row.get(1)?,
                        remote_id: row.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(err)
    }

    pub fn import(&self, chat: &str, turns: &[Turn]) -> Result<(), String> {
        if turns.is_empty() {
            return Err("No messages to import.".into());
        }
        let mut db = self.db.lock().map_err(err)?;
        let tx = db.transaction().map_err(err)?;
        let added = tx
            .execute(
                "INSERT INTO chats(id,agent,project,title,updated,remote_id)
             SELECT id,agent,project,title,updated,remote_id FROM available_sessions WHERE id=?",
                [chat],
            )
            .map_err(err)?;
        if added > 0 {
            let mut insert = tx.prepare(
                "INSERT INTO turns(id,chat,prompt,files,blocks,error,stopped) VALUES(?,?,?,'[]',?,?,?)"
            ).map_err(err)?;
            for turn in turns {
                insert
                    .execute(params![
                        turn.id,
                        chat,
                        turn.prompt,
                        serde_json::to_string(&turn.blocks).map_err(err)?,
                        turn.error,
                        turn.stopped
                    ])
                    .map_err(err)?;
            }
        }
        tx.commit().map_err(err)
    }

    pub fn history(&self, chat: &str) -> Result<Vec<Turn>, String> {
        let db = self.db.lock().map_err(err)?;
        let mut stmt = db.prepare(
            "SELECT id, prompt, files, blocks, error, stopped, badges, replaces FROM turns WHERE chat=? ORDER BY rowid",
        ).map_err(err)?;
        let rows = stmt
            .query_map([chat], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get::<_, String>(6)?,
                    row.get(7)?,
                ))
            })
            .map_err(err)?;
        rows.map(|row| {
            let (id, prompt, files, blocks, error, stopped, badges, replaces) = row.map_err(err)?;
            Ok(Turn {
                id,
                replaces,
                prompt,
                badges: serde_json::from_str(&badges).map_err(err)?,
                files: serde_json::from_str(&files).map_err(err)?,
                blocks: serde_json::from_str(&blocks).map_err(err)?,
                error,
                stopped,
            })
        })
        .collect()
    }

    pub fn add_project(&self, path: &str) -> Result<bool, String> {
        self.db
            .lock()
            .map_err(err)?
            .execute("INSERT OR IGNORE INTO projects VALUES (?)", [path])
            .map(|inserted| inserted == 1)
            .map_err(err)
    }

    pub fn remove_project(&self, path: &str) -> Result<(), String> {
        self.db
            .lock()
            .map_err(err)?
            .execute("DELETE FROM projects WHERE path=?", [path])
            .map_err(|_| "This project still has chats. Remove its chats first.".to_owned())?;
        Ok(())
    }

    pub fn directory(&self, project: Option<&str>, chat: &str) -> Result<PathBuf, String> {
        let db = self.db.lock().map_err(err)?;
        if let Some(path) = project {
            let known = db
                .query_row("SELECT 1 FROM projects WHERE path=?", [path], |_| Ok(()))
                .optional()
                .map_err(err)?;
            if known.is_none() || !std::path::Path::new(path).is_dir() {
                return Err("Project folder unavailable. Choose an existing folder.".into());
            }
            return Ok(path.into());
        }
        let root: Option<String> = db
            .query_row("SELECT fork_root FROM chats WHERE id=?", [chat], |row| {
                row.get(0)
            })
            .optional()
            .map_err(err)?
            .flatten();
        let id = Uuid::parse_str(root.as_deref().unwrap_or(chat)).map_err(err)?;
        let path = self.root.join("chats").join(id.to_string());
        std::fs::create_dir_all(&path).map_err(err)?;
        Ok(path)
    }

    pub fn turn_path(&self, turn: &str, source: &str) -> Result<PathBuf, String> {
        if !is_local_path(source) {
            return Err("Expected a local path.".into());
        }
        let (chat, project, attached): (String, Option<String>, bool) = self.db.lock().map_err(err)?
            .query_row(
                "SELECT chats.id, project, EXISTS(SELECT 1 FROM json_each(turns.files) WHERE value=?2)
                 FROM turns JOIN chats ON turns.chat=chats.id WHERE turns.id=?1",
                params![turn, source],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).map_err(err)?;
        let source = Path::new(source);
        if attached && source.is_absolute() && !source.is_symlink() {
            return source.canonicalize().map_err(err);
        }
        let root = self
            .directory(project.as_deref(), &chat)?
            .canonicalize()
            .map_err(err)?;
        let path = root
            .join(source)
            .canonicalize()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => "The linked file could not be found.".to_owned(),
                _ => err(e),
            })?;
        if !path.starts_with(&root) {
            return Err("This file is outside the chat’s folder.".into());
        }
        Ok(path)
    }

    pub fn edit(&self, chat: &str, action: &str, title: &str) -> Result<(), String> {
        let mut db = self.db.lock().map_err(err)?;
        match action {
            "rename" if !title.trim().is_empty() => db.execute(
                "UPDATE chats SET title=? WHERE id=?",
                params![title.trim(), chat],
            ),
            "pin" => db.execute("UPDATE chats SET pinned=NOT pinned WHERE id=?", [chat]),
            "hide" => db.execute(
                "UPDATE agent_sessions SET hidden=1,title='' WHERE id=?",
                [chat],
            ),
            "delete" => {
                let tx = db.transaction().map_err(err)?;
                tx.execute(
                    "INSERT INTO agent_sessions(id,project,agent,remote_id,title,updated,hidden)
                     SELECT id,project,agent,remote_id,'',0,1 FROM chats
                     WHERE id=? AND project IS NOT NULL AND remote_id IS NOT NULL
                     ON CONFLICT(project,agent,remote_id) DO UPDATE SET hidden=1,title=''",
                    [chat],
                )
                .map_err(err)?;
                tx.execute("DELETE FROM chats WHERE id=?", [chat])
                    .map_err(err)?;
                return tx.commit().map_err(err);
            }
            _ => return Err("Invalid chat action".into()),
        }
        .map_err(err)?;
        Ok(())
    }

    pub fn begin(&self, req: &Request) -> Result<Session, String> {
        let cwd = self.directory(req.project.as_deref(), &req.chat)?;
        let mut db = self.db.lock().map_err(err)?;
        let tx = db.transaction().map_err(err)?;
        let title = suggested_title(&req.prompt);
        tx.execute(
            "INSERT INTO chats (id,agent,project,title,updated) VALUES (?,?,?,?,unixepoch())
             ON CONFLICT(id) DO UPDATE SET updated=unixepoch()",
            params![req.chat, req.agent.key(), req.project, title],
        )
        .map_err(err)?;
        let (remote_id, forked): (Option<String>, bool) = tx
            .query_row(
                "SELECT remote_id, fork_root IS NOT NULL FROM chats WHERE id=? AND agent=? AND project IS ?",
                params![req.chat, req.agent.key(), req.project],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "The chat belongs to another agent or project.".to_owned())?;
        let context = if forked && remote_id.is_none() {
            forks::context(&tx, &req.chat).map_err(err)?
        } else {
            String::new()
        };
        if let Some(previous) = &req.replaces {
            let prompt: String = tx
                .query_row(
                    "SELECT prompt FROM turns WHERE id=?1 AND chat=?2 AND
                 rowid=(SELECT max(rowid) FROM turns WHERE chat=?2)",
                    params![previous, req.chat],
                    |row| row.get(0),
                )
                .optional()
                .map_err(err)?
                .ok_or("Only the last message can be edited.")?;
            tx.execute(
                "UPDATE chats SET title=?1 WHERE id=?2 AND title=?3 AND
                 (SELECT count(*) FROM turns WHERE chat=?2 AND replaces IS NULL)=1",
                params![title, req.chat, suggested_title(&prompt)],
            )
            .map_err(err)?;
        }
        tx.execute(
            "INSERT INTO turns (id,chat,prompt,files,badges,replaces) VALUES (?,?,?,?,?,?)",
            params![
                req.turn,
                req.chat,
                req.prompt,
                serde_json::to_string(&req.files).map_err(err)?,
                serde_json::to_string(&req.badges).map_err(err)?,
                req.replaces,
            ],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(Session {
            cwd,
            remote_id,
            context,
        })
    }

    pub fn finish(&self, chat: &str, session: &Session, turn: &Turn) -> Result<(), String> {
        let mut db = self.db.lock().map_err(err)?;
        let tx = db.transaction().map_err(err)?;
        tx.execute(
            "UPDATE chats SET remote_id=?,updated=unixepoch() WHERE id=?",
            params![session.remote_id, chat],
        )
        .map_err(err)?;
        tx.execute(
            "UPDATE turns SET blocks=?,error=?,stopped=? WHERE id=?",
            params![
                serde_json::to_string(&turn.blocks).map_err(err)?,
                turn.error,
                turn.stopped,
                turn.id
            ],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }
}

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_paths_exclude_network_shares_and_devices() {
        assert!(is_local_path("output/image.png"));
        assert!(is_local_path(r"C:\output\image.png"));
        assert_eq!(is_local_path(r"\\?\C:\output\image.png"), cfg!(windows));
        for path in [
            "",
            "//server/share",
            r"\\server\share",
            r"\\?\UNC\server\share",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device",
        ] {
            assert!(!is_local_path(path), "{path}");
        }
    }

    #[test]
    fn global_search_returns_the_latest_matching_turn_and_refreshes_finished_replies() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().into()).unwrap();
        store.db.lock().unwrap().execute_batch(
            r#"INSERT INTO chats(id,agent,title,updated) VALUES
                 ('a','codex','Books',2), ('b','claude','Café notes',1);
               INSERT INTO turns(id,chat,prompt,files,blocks) VALUES
                 ('first','a','Look for 100%_ready','[]','[{"kind":"text","text":"Visit the **Café** today."}]'),
                 ('second','a','Next','[]','[]');"#,
        ).unwrap();
        let chats = store.library("CAFÉ").unwrap().chats;
        assert_eq!(chats.len(), 2);
        assert_eq!(chats[0].hit.as_ref().unwrap().turn, "first");
        assert!(chats[1].hit.is_none());
        let phrase = store.library("the café").unwrap().chats;
        assert!(phrase[0].hit.as_ref().unwrap().preview.contains("the Café"));
        assert!(store.library("kind").unwrap().chats.is_empty());
        assert_eq!(store.library("100%_").unwrap().chats.len(), 1);
        assert!(store.library("100xyz").unwrap().chats.is_empty());
        store
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE turns SET blocks=? WHERE id='second'",
                [r#"[{"kind":"tool","text":"Run command","detail":"cat café.txt"}]"#],
            )
            .unwrap();
        let updated = store.library("café").unwrap().chats;
        let hit = updated[0].hit.as_ref().unwrap();
        assert_eq!(hit.turn, "second");
        assert_eq!(hit.preview, "cat café.txt");
        store.edit("a", "delete", "").unwrap();
        assert_eq!(store.library("café").unwrap().chats.len(), 1);
    }

    #[test]
    fn automatic_titles_normalize_spaces_and_limit_unicode_characters() {
        let prefix = "🐝".repeat(36);
        assert_eq!(suggested_title(&format!("{prefix} extra")), prefix);
        assert_eq!(suggested_title("  Hello\n   Hive "), "Hello Hive");
    }

    #[test]
    fn only_the_last_turn_can_be_revised_and_versions_survive_restart() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path().into()).unwrap();
        let mut req = Request {
            chat: Uuid::new_v4().to_string(),
            turn: Uuid::new_v4().to_string(),
            agent: Agent::Codex,
            replaces: None,
            project: None,
            prompt: "Original question".into(),
            system_prompt: None,
            files: vec![],
            badges: vec![],
            model: "".into(),
            effort: "".into(),
            permission: Default::default(),
        };
        let mut session = store.begin(&req).unwrap();
        session.remote_id = Some("saved".into());
        let mut original = store.history(&req.chat).unwrap().pop().unwrap();
        original.blocks.push(Block::Text {
            text: "partial".into(),
        });
        store.finish(&req.chat, &session, &original).unwrap();

        req.replaces = Some(req.turn.clone());
        req.turn = Uuid::new_v4().to_string();
        req.prompt = "Use $docs".into();
        req.badges.push(Badge {
            from: 4,
            to: 9,
            kind: BadgeKind::Skill,
        });
        req.files = vec!["/tmp/new".into()];
        let resumed = store.begin(&req).unwrap();
        assert_eq!(resumed.remote_id, session.remote_id);
        assert_eq!(store.library("").unwrap().chats[0].title, req.prompt);
        let edited = req.turn.clone();
        req.turn = Uuid::new_v4().to_string();
        assert!(store.begin(&req).is_err());
        store.edit(&req.chat, "rename", "Custom").unwrap();
        req.replaces = Some(edited.clone());
        req.prompt = "Another edit".into();
        req.badges.clear();
        store.begin(&req).unwrap();
        drop(store);

        let store = Store::open(temp.path().into()).unwrap();
        let turns = store.history(&req.chat).unwrap();
        assert_eq!(turns.len(), 3);
        assert!(turns[0].stopped);
        assert_eq!(turns[0].blocks.len(), 1);
        assert_eq!(turns[1].replaces.as_ref(), Some(&original.id));
        assert_eq!(turns[1].files, req.files);
        assert_eq!(turns[1].badges.len(), 1);
        assert_eq!(turns[2].replaces, Some(edited));
        assert_eq!(store.library("").unwrap().chats[0].title, "Custom");
    }

    #[test]
    fn existing_turns_open_without_badges() {
        let root = tempfile::tempdir().unwrap();
        let db = Connection::open(root.path().join("workspace.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TABLE turns (id TEXT PRIMARY KEY, chat TEXT, prompt TEXT, files TEXT, blocks TEXT, error TEXT, stopped INTEGER);
             INSERT INTO turns VALUES ('turn', 'chat', 'Show $HOME', '[]', '[]', NULL, 0);",
        ).unwrap();
        drop(db);
        let store = Store::open(root.path().to_owned()).unwrap();
        let turns = store.history("chat").unwrap();
        assert_eq!(turns[0].prompt, "Show $HOME");
        assert!(turns[0].badges.is_empty());
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    fn summary() -> Summary {
        Summary {
            id: "native-1".into(),
            title: "External discussion".into(),
            updated: 42,
        }
    }

    fn turn() -> Turn {
        Turn {
            id: Uuid::new_v4().to_string(),
            replaces: None,
            prompt: "Original question".into(),
            blocks: vec![Block::Text {
                text: "Original reply".into(),
            }],
            stopped: false,
            error: None,
            badges: vec![],
            files: vec![],
        }
    }

    #[test]
    fn discovered_chat_imports_once_and_resumes_original_id_after_restart() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().to_str().unwrap();
        let store = Store::open(root.path().into()).unwrap();
        store.add_project(project).unwrap();
        store
            .index_sessions(project, Agent::Codex, vec![summary(), summary()])
            .unwrap();
        let chats = store.library("external").unwrap().chats;
        assert_eq!(chats.len(), 1);
        assert!(chats[0].external);
        let chat = &chats[0].id;
        assert!(store.history(chat).unwrap().is_empty());
        assert_eq!(store.pending(chat).unwrap().unwrap().remote_id, "native-1");
        store
            .index_sessions(project, Agent::Codex, vec![summary()])
            .unwrap();
        assert_eq!(store.library("").unwrap().chats[0].id, *chat);
        store.import(chat, &[turn()]).unwrap();
        store.import(chat, &[turn()]).unwrap();
        store.edit(chat, "rename", "Custom title").unwrap();
        drop(store);
        let store = Store::open(root.path().into()).unwrap();
        store
            .index_sessions(project, Agent::Codex, vec![summary()])
            .unwrap();
        assert!(store.pending(chat).unwrap().is_none());
        assert_eq!(store.history(chat).unwrap().len(), 1);
        let chats = store.library("").unwrap().chats;
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].title, "Custom title");
        assert!(!chats[0].external);
        let req = Request {
            replaces: None,
            agent: Agent::Codex,
            project: Some(project.into()),
            chat: chat.clone(),
            turn: Uuid::new_v4().to_string(),
            prompt: "Follow-up".into(),
            system_prompt: None,
            files: vec![],
            badges: vec![],
            model: "".into(),
            effort: "".into(),
            permission: Default::default(),
        };
        let session = store.begin(&req).unwrap();
        assert_eq!(session.remote_id.as_deref(), Some("native-1"));
        assert_eq!(session.cwd, root.path());
        assert_eq!(store.history(chat).unwrap().len(), 2);
        store.edit(chat, "delete", "").unwrap();
        store
            .index_sessions(project, Agent::Codex, vec![summary()])
            .unwrap();
        assert!(store.library("").unwrap().chats.is_empty());
    }

    #[test]
    fn only_new_projects_trigger_discovery_across_restarts() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path().into()).unwrap();
        assert!(store.add_project("one").unwrap());
        assert!(!store.add_project("one").unwrap());
        drop(store);
        let store = Store::open(root.path().into()).unwrap();
        assert!(!store.add_project("one").unwrap());
        assert!(store.add_project("two").unwrap());
    }

    #[test]
    fn refresh_hide_and_project_removal_are_scoped() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path().into()).unwrap();
        store.add_project("one").unwrap();
        store.add_project("two").unwrap();
        for (path, agent) in [
            ("one", Agent::Claude),
            ("one", Agent::Codex),
            ("two", Agent::Claude),
        ] {
            store.index_sessions(path, agent, vec![summary()]).unwrap();
        }
        let chats = store.library("").unwrap().chats;
        assert_eq!(chats.len(), 3);
        let hidden = chats.iter().find(|c| c.agent == Agent::Codex).unwrap();
        store.edit(&hidden.id, "hide", "").unwrap();
        store
            .index_sessions("one", Agent::Codex, vec![summary()])
            .unwrap();
        assert_eq!(store.library("").unwrap().chats.len(), 2);
        store.index_sessions("one", Agent::Claude, vec![]).unwrap();
        let chats = store.library("").unwrap().chats;
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].project.as_deref(), Some("two"));
        store.remove_project("two").unwrap();
        assert!(store.library("").unwrap().chats.is_empty());
    }
}

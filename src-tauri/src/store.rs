use crate::agents::{Agent, Block, Request, history::Summary};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex};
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
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&root).map_err(err)?;
        let db = Connection::open(root.join("workspace.sqlite3")).map_err(err)?;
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
        if db
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .map_err(err)?
            == 0
        {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE turns ADD COLUMN badges TEXT NOT NULL DEFAULT '[]';
                 PRAGMA user_version = 1;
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
        let projects = db
            .prepare("SELECT path FROM projects ORDER BY rowid DESC")
            .map_err(err)?
            .query_map([], |row| row.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        let mut stmt = db
            .prepare(
                "SELECT id, agent, project, title, pinned, updated, 0 AS external FROM chats
             WHERE ?1 = '' OR instr(lower(title),lower(?1)) > 0
             OR EXISTS (SELECT 1 FROM turns WHERE chat = chats.id AND
              (instr(lower(prompt),lower(?1)) > 0 OR instr(lower(blocks),lower(?1)) > 0))
             UNION ALL
             SELECT id,agent,project,title,0,updated,1 FROM available_sessions
             WHERE ?1 = '' OR instr(lower(title),lower(?1)) > 0
             ORDER BY pinned DESC, updated DESC, id DESC",
            )
            .map_err(err)?;
        let chats = stmt
            .query_map([query], |row| {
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
            "SELECT id, prompt, files, blocks, error, stopped, badges FROM turns WHERE chat=? ORDER BY rowid",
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
                ))
            })
            .map_err(err)?;
        rows.map(|row| {
            let (id, prompt, files, blocks, error, stopped, badges) = row.map_err(err)?;
            Ok(Turn {
                id,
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

    pub fn add_project(&self, path: &str) -> Result<(), String> {
        self.db
            .lock()
            .map_err(err)?
            .execute("INSERT OR IGNORE INTO projects VALUES (?)", [path])
            .map_err(err)?;
        Ok(())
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
        let id = uuid::Uuid::parse_str(chat).map_err(err)?;
        let path = self.root.join("chats").join(id.to_string());
        std::fs::create_dir_all(&path).map_err(err)?;
        Ok(path)
    }

    pub fn image_path(&self, turn: &str, source: &str) -> Result<PathBuf, String> {
        let (chat, project, attached): (String, Option<String>, bool) = self.db.lock().map_err(err)?
            .query_row(
                "SELECT chats.id, project, EXISTS(SELECT 1 FROM json_each(turns.files) WHERE value=?2)
                 FROM turns JOIN chats ON turns.chat=chats.id WHERE turns.id=?1",
                params![turn, source],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).map_err(err)?;
        let source = std::path::Path::new(source);
        if attached && source.is_absolute() && !source.is_symlink() {
            return source.canonicalize().map_err(err);
        }
        let root = self
            .directory(project.as_deref(), &chat)?
            .canonicalize()
            .map_err(err)?;
        let path = root.join(source).canonicalize().map_err(err)?;
        if !path.starts_with(&root) {
            return Err("Image is outside this chat's folder.".into());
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
        let title = req.prompt.split_whitespace().collect::<Vec<_>>().join(" ");
        let title: String = title.chars().take(72).collect();
        tx.execute(
            "INSERT INTO chats (id,agent,project,title,updated) VALUES (?,?,?,?,unixepoch())
             ON CONFLICT(id) DO UPDATE SET updated=unixepoch()",
            params![req.chat, req.agent.key(), req.project, title],
        )
        .map_err(err)?;
        let remote_id = tx
            .query_row(
                "SELECT remote_id FROM chats WHERE id=? AND agent=? AND project IS ?",
                params![req.chat, req.agent.key(), req.project],
                |row| row.get(0),
            )
            .map_err(|_| "The chat belongs to another agent or project.".to_owned())?;
        tx.execute(
            "INSERT INTO turns (id,chat,prompt,files,badges) VALUES (?,?,?,?,?)",
            params![
                req.turn,
                req.chat,
                req.prompt,
                serde_json::to_string(&req.files).map_err(err)?,
                serde_json::to_string(&req.badges).map_err(err)?
            ],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(Session { cwd, remote_id })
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
            agent: Agent::Codex,
            project: Some(project.into()),
            chat: chat.clone(),
            turn: Uuid::new_v4().to_string(),
            prompt: "Follow-up".into(),
            files: vec![],
            badges: vec![],
            model: "".into(),
            effort: "".into(),
            plan: false,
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

use super::{Agent, Chat, Connection, Store, Uuid, err, params};

pub struct ForkSource {
    pub agent: Agent,
    pub project: Option<String>,
    pub remote_id: Option<String>,
    last_turn: String,
}

impl Store {
    pub fn fork_source(&self, chat: &str) -> Result<ForkSource, String> {
        self.db
            .lock()
            .map_err(err)?
            .query_row(
                "SELECT c.agent, c.project, c.remote_id, t.id FROM chats c
             JOIN turns t ON t.chat=c.id WHERE c.id=? ORDER BY t.rowid DESC LIMIT 1",
                [chat],
                |row| {
                    Ok(ForkSource {
                        agent: row
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| rusqlite::Error::InvalidQuery)?,
                        project: row.get(1)?,
                        remote_id: row.get(2)?,
                        last_turn: row.get(3)?,
                    })
                },
            )
            .map_err(err)
    }

    pub fn fork_chat(
        &self,
        chat: &str,
        source: ForkSource,
        remote: Option<String>,
    ) -> Result<Chat, String> {
        let mut db = self.db.lock().map_err(err)?;
        let tx = db.transaction().map_err(err)?;
        if let Some(id) = &remote {
            let known: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM chats WHERE agent=? AND remote_id=?)",
                    params![source.agent.key(), id],
                    |row| row.get(0),
                )
                .map_err(err)?;
            if id.is_empty() || known {
                return Err("The agent did not create a separate session.".into());
            }
        }
        let id = Uuid::new_v4().to_string();
        let fork = tx.query_row(
            "INSERT INTO chats(id,agent,project,title,updated,remote_id,fork_root)
             SELECT ?1,agent,project,'Fork of ' || title,unixepoch(),?2,coalesce(fork_root,id)
             FROM chats WHERE id=?3 AND ?4=(SELECT id FROM turns WHERE chat=?3 ORDER BY rowid DESC LIMIT 1)
             RETURNING title,updated",
            params![id,remote,chat,source.last_turn],
            |row| Ok(Chat {
                id: id.clone(),
                title: row.get(0)?,
                updated: row.get(1)?,
                agent: source.agent,
                project: source.project,
                pinned: false,
                external: false,
                hit: None,
            }),
        ).map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "The chat changed. Try forking it again.".into(),
            _ => err(e),
        })?;
        tx.execute(
            "WITH ids AS MATERIALIZED (SELECT id, lower(hex(randomblob(16))) AS copy FROM turns WHERE chat=?1)
             INSERT INTO turns(id,chat,prompt,files,blocks,error,stopped,badges,replaces)
             SELECT ids.copy,?2,t.prompt,t.files,t.blocks,t.error,t.stopped,t.badges,previous.copy
             FROM turns t JOIN ids ON ids.id=t.id LEFT JOIN ids previous ON previous.id=t.replaces
             WHERE t.chat=?1 ORDER BY t.rowid",
            params![chat,id],
        ).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(fork)
    }
}

pub(super) fn context(db: &Connection, chat: &str) -> rusqlite::Result<String> {
    const LIMIT: usize = 64 * 1024;
    let mut stmt = db.prepare(
        "SELECT json_object('user',prompt,'files',json(files),'assistant',
            (SELECT group_concat(value->>'text',char(10)) FROM json_each(blocks) WHERE value->>'kind'='text'))
         FROM turns WHERE chat=?1 AND id NOT IN
            (SELECT replaces FROM turns WHERE chat=?1 AND replaces IS NOT NULL)
         ORDER BY rowid DESC",
    )?;
    let mut rows = stmt.query([chat])?;
    let mut remaining = LIMIT;
    let mut lines = Vec::new();
    while let Some(row) = rows.next()? {
        let line: String = row.get(0)?;
        if line.len() > remaining {
            lines.push(format!(
                "…{}",
                &line[line.ceil_char_boundary(line.len() - remaining)..]
            ));
            break;
        }
        remaining -= line.len();
        lines.push(line);
    }
    lines.reverse();
    Ok(lines.join("\n"))
}

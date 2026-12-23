use crate::models::{Playbook, SearchMatch};
use anyhow::Result;
use rusqlite::{Connection, ffi::sqlite3_auto_extension, params};
use sqlite_vec::sqlite3_vec_init;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Once;
use zerocopy::AsBytes;

static INIT_VEC: Once = Once::new();

pub struct VectorStore {
    conn: Connection,
}

impl VectorStore {
    pub fn open<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        type SqliteAutoExtFn = unsafe extern "C" fn(
            *mut rusqlite::ffi::sqlite3,
            *mut *mut std::ffi::c_char,
            *const rusqlite::ffi::sqlite3_api_routines,
        ) -> std::ffi::c_int;

        INIT_VEC.call_once(|| unsafe {
            sqlite3_auto_extension(Some(std::mem::transmute::<*const (), SqliteAutoExtFn>(
                sqlite3_vec_init as *const (),
            )));
        });

        let conn = Connection::open(db_path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS playbooks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                stack TEXT NOT NULL,
                summary TEXT NOT NULL,
                template_code TEXT NOT NULL,
                gotchas TEXT NOT NULL,
                usage_count INTEGER DEFAULT 1
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS vec_playbooks USING vec0(
                embedding float[384]
            );
            ",
        )?;
        Ok(())
    }

    pub fn insert_playbook(&mut self, playbook: &Playbook, embedding: &[f32]) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let gotchas_json = serde_json::to_string(&playbook.gotchas)?;

        tx.execute(
            "INSERT INTO playbooks (title,stack,summary, template_code,gotchas,usage_count)
            VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                playbook.title,
                playbook.stack,
                playbook.summary,
                playbook.template_code,
                gotchas_json,
                playbook.usage_count
            ],
        )?;

        let row_id = tx.last_insert_rowid();

        tx.execute(
            "INSERT INTO vec_playbooks (rowid,embedding) VALUES (?1,?2)",
            params![row_id, embedding.as_bytes()],
        )?;

        tx.commit()?;
        Ok(row_id)
    }

    pub fn insert_playbooks_batch(&mut self, items: &[(Playbook, Vec<f32>)]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }

        let tx = self.conn.transaction()?;
        let mut count = 0;

        for (playbook, embedding) in items {
            let gotchas_json = serde_json::to_string(&playbook.gotchas)?;
            tx.execute(
                "INSERT INTO playbooks (title,stack,summary,template_code,gotchas,usage_count) 
                VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    playbook.title,
                    playbook.stack,
                    playbook.summary,
                    playbook.template_code,
                    gotchas_json,
                    playbook.usage_count
                ],
            )?;

            let row_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO vec_playbooks (rowid,embedding) VALUES (?1,?2)",
                params![row_id, embedding.as_bytes()],
            )?;
            count += 1;
        }

        tx.commit()?;
        Ok(count)
    }

    pub fn delete_by_title_prefix(&mut self, prefix: &str) -> Result<usize> {
        let pattern = format!("{prefix}%");
        let tx = self.conn.transaction()?;

        let mut stmt = tx.prepare("SELECT id FROM playbooks WHERE title LIKE ?1")?;
        let ids: Vec<i64> = stmt
            .query_map(params![pattern], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        for id in &ids {
            tx.execute("DELETE FROM vec_playbooks WHERE rowid = ?1", params![id])?;
            tx.execute("DELETE FROM playbooks WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    pub fn list_playbook(&self) -> Result<Vec<Playbook>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,title,stack,summary,template_code,gotchas,usage_count
            FROM playbooks ORDER BY usage_count DESC, id DESC",
        )?;

        let rows = stmt.query_map([], |row| {
            let gotchas_str: String = row.get(5)?;
            Ok(Playbook {
                id: Some(row.get(0)?),
                title: row.get(1)?,
                stack: row.get(2)?,
                summary: row.get(3)?,
                template_code: row.get(4)?,
                gotchas: serde_json::from_str(&gotchas_str).unwrap_or_default(),
                usage_count: row.get(6)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn get_playbook(&self, id: i64) -> Result<Option<Playbook>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,title,stack,summary,template_code,gotchas,usage_count
            FROM playbooks WHERE id = ?1",
        )?;

        let mut rows = stmt.query_map(params![id], |row| {
            let gotchas_str: String = row.get(5)?;
            Ok(Playbook {
                id: Some(row.get(0)?),
                title: row.get(1)?,
                stack: row.get(2)?,
                summary: row.get(3)?,
                template_code: row.get(4)?,
                gotchas: serde_json::from_str(&gotchas_str).unwrap_or_default(),
                usage_count: row.get(6)?,
            })
        })?;

        match rows.next() {
            Some(pb) => Ok(Some(pb?)),
            None => Ok(None),
        }
    }

    pub fn list_curated_playbooks(&self) -> Result<Vec<Playbook>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,title, stack, summary, template_code, gotchas, usage_count
                 FROM playbooks
                 WHERE title NOT LIKE '[Code] %' 
                 ORDER BY usage_count DESC, id DESC",
        )?;

        let rows = stmt.query_map([], |row| {
            let gotchas_str: String = row.get(5)?;
            Ok(Playbook {
                id: Some(row.get(0)?),
                title: row.get(1)?,
                stack: row.get(2)?,
                summary: row.get(3)?,
                template_code: row.get(4)?,
                gotchas: serde_json::from_str(&gotchas_str).unwrap_or_default(),
                usage_count: row.get(6)?,
            })
        })?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item?);
        }
        Ok(list)
    }

    pub fn increment_usage(&mut self, ids: &[i64]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }

        let tx = self.conn.transaction()?;

        {
            let mut stmt =
                tx.prepare("UPDATE playbooks SET usage_count = usage_count + 1 WHERE id = ?1")?;
            for id in ids {
                stmt.execute(params![id])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn list_indexed_repos(&self) -> Result<Vec<(String, usize)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT title FROM playbooks WHERE title LIKE '[Code] %'")?;

        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();

        for row in rows {
            let title = row?;
            if let Some(rest) = title.strip_prefix("[Code] ") {
                let repo = rest.split(':').next().unwrap_or("Unknown").to_string();
                *counts.entry(repo).or_insert(0) += 1;
            }
        }

        Ok(counts.into_iter().collect())
    }

    pub fn update_playbook(
        &mut self,
        id: i64,
        playbook: &Playbook,
        embedding: &[f32],
        increment_usage: bool,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        let gotchas_json = serde_json::to_string(&playbook.gotchas)?;

        if increment_usage {
            tx.execute(
                "UPDATE playbooks
                     SET title = ?1, stack = ?2, summary = ?3, template_code = ?4, gotchas = ?5, usage_count = usage_count + 1
                     WHERE id = ?6",
                 params![
                    playbook.title,
                    playbook.stack,
                    playbook.summary,
                    playbook.template_code,
                    gotchas_json,
                    id
                 ],
            )?;
        } else {
            tx.execute(
                "UPDATE playbooks
                     SET title = ?1, stack = ?2, summary = ?3, template_code = ?4, gotchas = ?5
                     WHERE id = ?6",
                params![
                    playbook.title,
                    playbook.stack,
                    playbook.summary,
                    playbook.template_code,
                    gotchas_json,
                    id
                ],
            )?;
        }

        tx.execute("DELETE FROM vec_playbooks WHERE rowid = ?1", params![id])?;
        tx.execute(
            "INSERT INTO vec_playbooks (rowid,embedding) VALUES (?1,?2)",
            params![id, embedding.as_bytes()],
        )?;

        tx.commit()?;
        Ok(())
    }

    pub fn delete_playbook(&mut self, id: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playbooks where id = ?1", params![id])?;
        tx.execute("DELETE FROM vec_playbooks WHERE rowid = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn search(&self, query_embedding: &[f32], limit: usize) -> Result<Vec<SearchMatch>> {
        let mut stmt = self.conn.prepare(
            "
            SELECT 
                p.id,p.title,p.stack,p.summary,
                p.template_code,p.gotchas,p.usage_count,v.distance
            FROM (
                SELECT rowid,distance
                FROM vec_playbooks
                WHERE embedding MATCH ?1
                ORDER BY distance
                LIMIT ?2
            ) v 
            JOIN playbooks p ON p.id = v.rowid
            ORDER BY v.distance;
            ",
        )?;

        let rows = stmt.query_map(params![query_embedding.as_bytes(), limit as i64], |row| {
            let gotchas_str: String = row.get(5)?;
            let gotchas: Vec<String> = serde_json::from_str(&gotchas_str).unwrap_or_default();

            Ok(SearchMatch {
                playbook: Playbook {
                    id: Some(row.get(0)?),
                    title: row.get(1)?,
                    stack: row.get(2)?,
                    summary: row.get(3)?,
                    template_code: row.get(4)?,
                    gotchas,
                    usage_count: row.get(6)?,
                },
                distance: row.get(7)?,
            })
        })?;

        let mut matches = Vec::new();
        for item in rows {
            matches.push(item?);
        }
        Ok(matches)
    }
}
